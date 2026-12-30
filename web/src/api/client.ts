import { madeBy, newChangeKey, responseBody } from "./boundary";
import { PATIENCE } from "@/lib/patience";

import { ApiError, errorBehaviour, NoAnswer } from "./errors";
import { routeUrl, type AnyInput, type RouteInput, type RouteTable } from "./route";
import type { ApiErrorBody, ApiErrorCode, ChangeKey } from "./types";

/**
 * The only module that uses the network. `request.ts`, `events.ts` and `upload.ts` are how the rest
 * of the UI reaches it.
 */

function isApiErrorCode(value: unknown): value is ApiErrorCode {
  return typeof value === "string" && Object.hasOwn(errorBehaviour, value);
}

/**
 * Narrows parsed JSON to the generated `ApiErrorBody`. Anything else (an HTML
 * page from a proxy, an unknown code from a newer server) is not one.
 */
function asApiErrorBody(value: unknown): ApiErrorBody | null {
  if (typeof value !== "object" || value === null) return null;
  if (!("code" in value && "message" in value && "field" in value)) return null;
  const { code, message, field } = value;
  if (!isApiErrorCode(code) || typeof message !== "string") return null;
  if (field !== null && typeof field !== "string") return null;
  return { code, message, field, made: "made" in value ? madeBy(value.made) : null };
}

/** Reads a failed response's body as an `ApiErrorBody`, tolerating non-JSON. */
async function readErrorBody(res: Response): Promise<ApiErrorBody | null> {
  try {
    return asApiErrorBody(JSON.parse(await res.text()));
  } catch {
    return null;
  }
}

/** `Retry-After` in seconds. The header may also hold a date, which our server never sends. */
function retryAfter(res: Response): number | null {
  const value = res.headers.get("Retry-After");
  return value !== null && /^\d+$/.test(value) ? Number(value) : null;
}

async function toApiError(what: string, res: Response): Promise<ApiError> {
  const body = await readErrorBody(res);
  const detail = body ? `${body.code}: ${body.message}` : res.statusText;
  const message = `${what} failed: ${res.status} ${detail}`.trim();
  return new ApiError(res.status, message, body, retryAfter(res));
}

/**
 * How many bytes of request bodies are kept alive at a time. A browser lets a page keep 64 KiB of
 * them on their way after it is gone, all its `keepalive` requests together, and refuses outright
 * the one that would go beyond. This stays a little under it.
 */
export const KEPT_ALIVE_BYTES = 60_000;

/**
 * How many requests are kept alive at a time. Chrome refuses the one beyond 256, whatever its
 * size. This stays under it, with room for a request that some other code keeps alive.
 */
export const KEPT_ALIVE_REQUESTS = 200;

/** The writes that are kept alive and not answered yet: how many, and the bytes of their bodies. */
const keptAlive = { requests: 0, bytes: 0 };

/**
 * Whether a write of `bytes` is kept alive, and what to call when it is over. A write changes
 * something the person did, and the moment after is when a tab is closed, reloaded or left with
 * Back: kept alive, the browser sends it and waits for the answer although the page is gone.
 *
 * What does not fit next to the writes that are already on their way, by their number or by
 * their size, goes out as an ordinary request: it is sent and answered as ever, and only a page
 * that goes in that very moment takes it along. Whoever writes more than fits, as a text of many
 * pages would, has to send it in parts.
 */
function keepAlive(bytes: number): { keepalive: boolean; over: () => void } {
  const fits =
    keptAlive.requests < KEPT_ALIVE_REQUESTS && keptAlive.bytes + bytes <= KEPT_ALIVE_BYTES;
  if (!fits) return { keepalive: false, over: () => undefined };
  keptAlive.requests += 1;
  keptAlive.bytes += bytes;
  return {
    keepalive: true,
    over: () => {
      keptAlive.requests -= 1;
      keptAlive.bytes -= bytes;
    },
  };
}

/**
 * What `fetch` is given for a request, and what to call when the request is over. A read can be
 * asked again by whoever comes back. A write cannot, so it is kept alive: see `keepAlive`. Unless
 * it `endsWithPage`: see `RequestOptions`.
 */
function outgoing(
  method: string,
  body: unknown,
  signal: AbortSignal | undefined,
  { endsWithPage = false, changeKey }: RequestOptions,
): { init: RequestInit; over: () => void } {
  const headers = new Headers({ Accept: "application/json" });
  const init: RequestInit = { method, headers };
  if (signal !== undefined) init.signal = signal;
  const text = body == null ? null : JSON.stringify(body);
  if (text !== null) {
    headers.set("Content-Type", "application/json");
    init.body = text;
  }
  if (method === "GET") return { init, over: () => undefined };
  // A browser may send a request a second time by itself: when a connection that it had kept
  // breaks before the answer. The name is the same then, and the server changes something once.
  headers.set("Change-Key", changeKey ?? newChangeKey());
  if (endsWithPage) return { init, over: () => undefined };
  const kept = keepAlive(new TextEncoder().encode(text ?? "").length);
  init.keepalive = kept.keepalive;
  return { init, over: kept.over };
}

/**
 * The time limit of a request: it is given up when the server was silent for `PATIENCE`. The time
 * is measured from the last sign of life, which is the beginning of the answer and every piece of
 * it, so a long answer on a slow line takes as long as it takes. A request that is given up is
 * taken back from the browser too: it would otherwise keep its connection, and a browser has six.
 * Every request has this limit, reads and writes alike.
 */
function limited(what: string, caller: AbortSignal | undefined) {
  const stop = new AbortController();
  const takeBack = () => {
    stop.abort();
  };
  if (caller?.aborted === true) takeBack();
  caller?.addEventListener("abort", takeBack);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let tooLate: (reason: NoAnswer) => void = () => undefined;
  const alive = () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      tooLate(new NoAnswer(what));
      takeBack();
    }, PATIENCE);
  };
  alive();
  return {
    signal: stop.signal,
    alive,
    /** Never settles but to say that the server was silent for too long. */
    silence: new Promise<never>((_resolve, reject) => {
      tooLate = reject;
    }),
    over: () => {
      clearTimeout(timer);
      caller?.removeEventListener("abort", takeBack);
    },
  };
}

/**
 * The text of an answer, read piece by piece, with `alive` told of each piece. The answer to a
 * write is small and is read in one go.
 */
async function heard(res: Response, alive: () => void): Promise<string> {
  if (res.body === null) return res.text();
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let text = "";
  for (;;) {
    const { done, value } = await reader.read();
    alive();
    if (done) return text + decoder.decode();
    text += decoder.decode(value, { stream: true });
  }
}

export interface RequestOptions {
  /**
   * For a write whose answer must not arrive once its page is gone, because the answer itself acts
   * on the browser, as the one to a sign-out does: it is not kept alive, and ends with the page.
   */
  endsWithPage?: boolean;
  /**
   * The name of the change, when the same one was sent before and got no answer: `named-once.ts`.
   * Without it a write is a change of its own, and gets a new name.
   */
  changeKey?: ChangeKey;
}

/**
 * A typed `request` over a table of routes. The route decides what goes in and what comes out;
 * `request.ts` holds the one for this app's own API. It fails with a `NoAnswer` when the server
 * says nothing for too long: see `limited`.
 */
export function createRequest<Routes extends RouteTable<Routes>>() {
  return async function request<Route extends keyof Routes & string>(
    route: Route,
    input: RouteInput<Routes[Route]>,
    signal?: AbortSignal,
    options: RequestOptions = {},
  ): Promise<Routes[Route]["response"]> {
    const parts: AnyInput = input;
    const { method, path, url } = routeUrl(route, parts);
    const limit = limited(`${method} ${path}`, signal);
    const { init, over } = outgoing(method, parts.body, limit.signal, options);
    const answered = async (): Promise<Routes[Route]["response"]> => {
      const res = await fetch(url, init);
      limit.alive();
      if (!res.ok) throw await toApiError(`${method} ${path}`, res);
      if (res.status === 204) return responseBody<Routes, Route>(route, null);
      const json: unknown =
        method === "GET" ? JSON.parse(await heard(res, limit.alive)) : await res.json();
      return responseBody<Routes, Route>(route, json);
    };
    try {
      return await Promise.race([answered(), limit.silence]);
    } finally {
      limit.over();
      over();
    }
  };
}

/** What a running upload tells: how many bytes of the file have gone so far. */
export interface UploadWatch {
  progress: (sent: number) => void;
}

/** The answer of the server as `fetch` would have given it. A 204 has no body to give. */
function answerOf(xhr: XMLHttpRequest): Response {
  const headers = new Headers();
  const wait = xhr.getResponseHeader("Retry-After");
  if (wait !== null) headers.set("Retry-After", wait);
  const hasBody = ![204, 205, 304].includes(xhr.status);
  const { status, statusText } = xhr;
  return new Response(hasBody ? xhr.responseText : null, { status, statusText, headers });
}

/**
 * Sends the bytes, and answers when the server has. A connection that breaks is a `TypeError`, as it
 * is for `fetch`, so that whoever puts a failure into words needs no second case.
 */
function send(
  to: { method: string; path: string; url: string },
  body: Blob,
  on: UploadWatch,
  signal: AbortSignal,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const stopped = () => new DOMException(`${to.method} ${to.path} was stopped`, "AbortError");
    if (signal.aborted) {
      reject(stopped());
      return;
    }
    const xhr = new XMLHttpRequest();
    const stop = () => xhr.abort();
    signal.addEventListener("abort", stop, { once: true });
    xhr.open(to.method, to.url);
    xhr.setRequestHeader("Accept", "application/json");
    xhr.setRequestHeader("Content-Type", "application/octet-stream");
    xhr.setRequestHeader("Change-Key", newChangeKey());
    xhr.upload.onprogress = (event) => on.progress(event.loaded);
    xhr.onload = () => resolve(answerOf(xhr));
    xhr.onerror = () => reject(new TypeError(`${to.method} ${to.path} failed: network error`));
    xhr.onabort = () => reject(stopped());
    xhr.onloadend = () => signal.removeEventListener("abort", stop);
    xhr.send(body);
  });
}

/**
 * A typed upload over a table of routes that take the bytes of a file. `fetch` cannot tell how far
 * an upload is, so this one speaks `XMLHttpRequest`; in everything else it is `request`: the same
 * addresses, and the same `ApiError` for an answer that is not 2xx.
 */
export function createUpload<Routes extends RouteTable<Routes>>() {
  return async function upload<Route extends keyof Routes & string>(
    route: Route,
    input: RouteInput<Routes[Route]> & { body: Blob },
    on: UploadWatch,
    signal: AbortSignal,
  ): Promise<Routes[Route]["response"]> {
    const parts: AnyInput = input;
    const to = routeUrl(route, parts);
    const res = await send(to, input.body, on, signal);
    if (!res.ok) throw await toApiError(`${to.method} ${to.path}`, res);
    return responseBody<Routes, Route>(route, res.status === 204 ? null : await res.json());
  };
}

/** Opens a WebSocket to a path on the server that sent this page. */
export function openSocket(path: string): WebSocket {
  const url = new URL(path, window.location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return new WebSocket(url);
}

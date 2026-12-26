import { responseBody } from "./boundary";
import { ApiError, errorBehaviour } from "./errors";
import { routeUrl, type AnyInput, type RouteInput, type RouteTable } from "./route";
import type { ApiErrorBody, ApiErrorCode } from "./types";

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
  return field === null || typeof field === "string" ? { code, message, field } : null;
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
 * A typed `request` over a table of routes. The route decides what goes in and what comes out;
 * `request.ts` holds the one for this app's own API.
 */
export function createRequest<Routes extends RouteTable<Routes>>() {
  return async function request<Route extends keyof Routes & string>(
    route: Route,
    input: RouteInput<Routes[Route]>,
    signal?: AbortSignal,
  ): Promise<Routes[Route]["response"]> {
    const parts: AnyInput = input;
    const { method, path, url } = routeUrl(route, parts);
    const headers = new Headers({ Accept: "application/json" });
    const init: RequestInit = { method, headers };
    if (signal !== undefined) init.signal = signal;
    if (parts.body != null) {
      headers.set("Content-Type", "application/json");
      init.body = JSON.stringify(parts.body);
    }
    const res = await fetch(url, init);
    if (!res.ok) throw await toApiError(`${method} ${path}`, res);
    return responseBody<Routes, Route>(route, res.status === 204 ? null : await res.json());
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

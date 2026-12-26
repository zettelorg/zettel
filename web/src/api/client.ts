import { responseBody } from "./boundary";
import { ApiError, errorBehaviour } from "./errors";
import { routeUrl, type AnyInput, type RouteInput, type RouteTable } from "./route";
import type { ApiErrorBody, ApiErrorCode } from "./types";

/**
 * The only module that uses the network. `request.ts` and `events.ts` are how the rest of the UI
 * reaches it.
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
 * The text of an answer, read piece by piece. `alive` is told of each piece, for a caller that
 * gives a request up only when nothing has come for a while, however long the whole takes.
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

/**
 * A typed `request` over a table of routes. Pass `alive` to be told whenever something of the
 * answer arrives. The route decides what goes in and what comes out;
 * `request.ts` holds the one for this app's own API.
 */
export function createRequest<Routes extends RouteTable<Routes>>() {
  return async function request<Route extends keyof Routes & string>(
    route: Route,
    input: RouteInput<Routes[Route]>,
    signal?: AbortSignal,
    alive?: () => void,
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
    alive?.();
    if (!res.ok) throw await toApiError(`${method} ${path}`, res);
    if (res.status === 204) return responseBody<Routes, Route>(route, null);
    const json: unknown =
      alive === undefined ? await res.json() : JSON.parse(await heard(res, alive));
    return responseBody<Routes, Route>(route, json);
  };
}

/** Opens a WebSocket to a path on the server that sent this page. */
export function openSocket(path: string): WebSocket {
  const url = new URL(path, window.location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return new WebSocket(url);
}

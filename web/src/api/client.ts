import { useQuery } from "@tanstack/react-query";

import { responseBody } from "./boundary";
import type { GetPath, GetRoutes } from "./routes";
import type { ApiErrorBody, ApiErrorCode } from "./types";

/**
 * Every `ApiErrorCode`, as a runtime set. `satisfies` makes this exhaustive in
 * both directions: a new Rust variant (after `mise run gen`) fails `tsc` here
 * until it is listed, and so does a stale one.
 */
const apiErrorCodes = {
  bad_request: true,
  unauthenticated: true,
  invalid_credentials: true,
  forbidden: true,
  cross_origin: true,
  not_found: true,
  conflict: true,
  email_taken: true,
  slug_taken: true,
  last_owner: true,
  last_admin: true,
  last_full_access: true,
  inherited_access_is_wider: true,
  access_would_change: true,
  page_trashed: true,
  parent_trashed: true,
  link_invalid: true,
  payload_too_large: true,
  rate_limited: true,
  internal: true,
  unavailable: true,
} as const satisfies Record<ApiErrorCode, true>;

function isApiErrorCode(value: unknown): value is ApiErrorCode {
  return typeof value === "string" && Object.hasOwn(apiErrorCodes, value);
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

/**
 * Non-2xx response from the API. `body` is the server's typed error when the
 * response carried one, and `null` when it did not (a proxy error page, a
 * gateway timeout), so callers can branch on `body?.code`.
 */
export class ApiError extends Error {
  readonly status: number;
  readonly body: ApiErrorBody | null;

  constructor(status: number, message: string, body: ApiErrorBody | null = null) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.body = body;
  }

  /** The server's error code, if the response carried an `ApiErrorBody`. */
  get code(): ApiErrorCode | null {
    return this.body?.code ?? null;
  }
}

/** Typed GET against the app's own API. The path decides the type: see `GetRoutes`. */
export async function getJson<Path extends GetPath>(
  path: Path,
  init?: RequestInit,
): Promise<GetRoutes[Path]> {
  const headers = new Headers(init?.headers);
  headers.set("Accept", "application/json");
  const res = await fetch(path, { ...init, headers });
  if (!res.ok) {
    const body = await readErrorBody(res);
    const detail = body ? `${body.code}: ${body.message}` : res.statusText;
    throw new ApiError(res.status, `GET ${path} failed: ${res.status} ${detail}`.trim(), body);
  }
  return responseBody(path, await res.json());
}

export const queryKeys = {
  info: ["api", "info"] as const,
  health: ["api", "health"] as const,
};

export function useInfo() {
  return useQuery({
    queryKey: queryKeys.info,
    queryFn: ({ signal }) => getJson("/api/info", { signal }),
  });
}

export function useHealth() {
  return useQuery({
    queryKey: queryKeys.health,
    queryFn: ({ signal }) => getJson("/api/health", { signal }),
    refetchInterval: 15_000,
  });
}

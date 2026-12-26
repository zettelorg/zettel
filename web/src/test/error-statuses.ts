import type { ApiErrorCode } from "../api/types";

/** The status the server sends each code with. `tooling/openapi.test.ts` compares it with the document. */
export const errorStatuses = {
  bad_request: 400,
  unauthenticated: 401,
  invalid_credentials: 401,
  forbidden: 403,
  reauthenticate: 403,
  password_sign_in_off: 403,
  cross_origin: 403,
  not_found: 404,
  method_not_allowed: 405,
  conflict: 409,
  email_taken: 409,
  slug_taken: 409,
  last_owner: 409,
  last_admin: 409,
  last_full_access: 409,
  inherited_access_is_wider: 409,
  access_would_change: 409,
  page_trashed: 409,
  parent_trashed: 409,
  link_invalid: 410,
  payload_too_large: 413,
  rate_limited: 429,
  internal: 500,
  unavailable: 503,
} as const satisfies Record<ApiErrorCode, number>;

import type { ApiErrorBody, ApiErrorCode, Made } from "./types";

/**
 * Who shows an error.
 *
 * - `sign_in`: the session is over. The sign-in dialog opens above the current page.
 * - `toast`: a message at the edge of the window. The page needs to do nothing.
 * - `inline`: the form or control that asked shows it, next to the field it is about.
 * - `page`: the screen shows "not found" instead of its content.
 */
export type ErrorBehaviour = "sign_in" | "inline" | "toast" | "page";

/** What the UI does with each code. `tsc` fails here on a code without an entry and on a stale one. */
export const errorBehaviour = {
  bad_request: "inline",
  unauthenticated: "sign_in",
  invalid_credentials: "inline",
  forbidden: "toast",
  reauthenticate: "sign_in",
  password_sign_in_off: "inline",
  cross_origin: "toast",
  workspaces_by_admins: "inline",
  workspaces_not_let_in: "inline",
  not_found: "page",
  unknown_route: "page",
  method_not_allowed: "toast",
  conflict: "toast",
  // Few ever come this far: see `done-before.ts`.
  already_done: "inline",
  email_taken: "inline",
  slug_taken: "inline",
  workspace_limit: "inline",
  last_owner: "toast",
  last_admin: "toast",
  last_full_access: "inline",
  inherited_access_is_wider: "inline",
  access_would_change: "inline",
  // A question to the person, which the screen that sent the change puts to them.
  would_be_public: "inline",
  page_trashed: "toast",
  title_changed: "inline",
  parent_trashed: "inline",
  page_damaged: "page",
  body_changed: "inline",
  value_changed: "inline",
  too_many_pages: "toast",
  import_running: "inline",
  not_your_import: "inline",
  link_invalid: "inline",
  payload_too_large: "toast",
  quota_exceeded: "toast",
  search_too_broad: "inline",
  rate_limited: "inline",
  page_busy: "toast",
  still_fetching: "toast",
  internal: "toast",
  outcome_unknown: "toast",
  unavailable: "toast",
} as const satisfies Record<ApiErrorCode, ErrorBehaviour>;

/**
 * An answer from the API that is not 2xx. `body` is the server's typed error when the answer
 * carried one, and `null` when it did not (a proxy's error page, a gateway timeout).
 */
export class ApiError extends Error {
  readonly status: number;
  readonly body: ApiErrorBody | null;
  /** Seconds to wait before trying again, from `Retry-After`. The server sends it with a 429 and a 503. */
  readonly retryAfter: number | null;

  constructor(
    status: number,
    message: string,
    body: ApiErrorBody | null = null,
    retryAfter: number | null = null,
  ) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.body = body;
    this.retryAfter = retryAfter;
  }

  /** The server's error code, if the answer carried an `ApiErrorBody`. */
  get code(): ApiErrorCode | null {
    return this.body?.code ?? null;
  }
}

/**
 * The server said nothing for too long, and the request was given up. Nothing is known about
 * what it did: for a write, the change may have been made.
 */
export class NoAnswer extends Error {
  constructor(what: string) {
    super(`${what} failed: the server did not answer in time`);
    this.name = "NoAnswer";
  }
}

/** The server's code for `error`, or `null` when it is not an answer that carried one. */
export function errorCode(error: unknown): ApiErrorCode | null {
  return error instanceof ApiError ? error.code : null;
}

/** Who shows `error`. One that carries no code has no field to stand next to, so it is a toast. */
export function behaviourOf(error: unknown): ErrorBehaviour {
  const code = errorCode(error);
  return code === null ? "toast" : errorBehaviour[code];
}

/** What the button says that takes back what nobody has seen the secret of, and makes another. */
export const REMAKE = "Take it back and make another";

/**
 * What was in the answer that got lost:
 *
 * - `link`: a new link for something that was there before, and has one at a time;
 * - `secret`: the secret of something new, which stays valid whatever is made next;
 * - `news`: nothing but how things are now, which any screen shows.
 */
export type Lost = "link" | "secret" | "news";

/** A change was made by the same request before, and what that answered cannot be had again. */
export class DoneBefore extends ApiError {
  readonly lost: Lost;

  constructor({ status, message, body }: ApiError, lost: Lost) {
    super(status, message, body);
    this.name = "DoneBefore";
    this.lost = lost;
  }
}

const lostWords: Record<Lost, string> = {
  link: "A new link was made, but it got lost on the way to you, and it cannot be shown again. Make another one, which takes its place.",
  secret:
    "It was made, but its secret got lost on the way to you, and it cannot be shown again. If it is in the list, revoke it there, and make another.",
  news: "This was done, but the answer got lost on the way to you. Look at what is there now before you do anything else.",
};

/** What was made and cannot be shown again, so it is taken back. `null`: it can be looked at. */
const lostSecrets: Record<Made["kind"], string | null> = {
  token: "The token was made,",
  invite: "The invite was made with a link,",
  page: null,
  copy: null,
  space: null,
  group: null,
  workspace: null,
  file: null,
  files: null,
  tag: null,
  import: null,
  ai_connection: null,
  ai_conversation: null,
  public_link: "The public link was made,",
  thread: null,
  comment: null,
  property: null,
  option: null,
  view: null,
};

function doneWords(error: ApiError): string {
  // It may have been made for another wish, and be in use: nobody is told to take it back.
  if (error instanceof DoneBefore && error.lost === "news") return lostWords.news;
  const made = error.body?.made ?? null;
  const secret = made === null ? null : lostSecrets[made.kind];
  if (secret !== null) {
    return `${secret} but it got lost on the way to you, and it cannot be shown again. Take it back and make another.`;
  }
  return lostWords[error instanceof DoneBefore ? error.lost : "news"];
}

/** One sentence about `error` for the person at the screen. Never a status, a URL or a stack. */
export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    // The one failure after which "try again" would be wrong.
    if (error.code === "outcome_unknown") {
      return "This took too long, and may be saved or not. Look before you try again.";
    }
    if (error.code === "already_done") return doneWords(error);
    if (error.body === null || error.status >= 500 || error.code === "internal") {
      return "Something went wrong on the server. Try again.";
    }
    const { message } = error.body;
    return message.charAt(0).toUpperCase() + message.slice(1);
  }
  if (error instanceof NoAnswer) {
    return "The server did not answer in time. Check your connection and try again.";
  }
  // `fetch` rejects with a TypeError when no answer came at all.
  if (error instanceof TypeError && /fetch|network|load failed/i.test(error.message)) {
    return "Could not reach the server. Check your connection and try again.";
  }
  return "Something went wrong. Try again.";
}

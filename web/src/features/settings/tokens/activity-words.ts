import type { ActivityOutcome, ApiErrorCode, Day } from "@/api/types";

import type { Deed, Undo } from "./operations";

/**
 * How to put back what a program did, as far as that goes. Nothing is kept beyond what these
 * say, so they promise no more.
 */
export const undoWords: Record<Undo, string> = {
  trash_it: "To undo it, put the page in the trash.",
  trash_copy:
    "To undo it, put this copy in the trash. The page that it was made from is another one, and stays.",
  restore_it:
    "To undo it, restore the page from the trash. That works until somebody deletes it for good.",
  move_back:
    "The old place is known, but not where the page stood among the others there: Move back puts it last.",
  put_back: "To undo it, press Put back.",
  by_hand:
    "To undo it, change it back by hand in the share dialog. Whoever has read the page meanwhile has read it.",
  from_backup: "Only a backup of the server brings it back.",
};

const refused = "the server refused it";
const tokenEnded = "the token was not valid any more";

/** Why a change was not made, after "It was not done: ". Most never happen to a token. */
const reasons: Record<ApiErrorCode, string> = {
  bad_request: "what the program sent was not valid",
  unauthenticated: tokenEnded,
  invalid_credentials: tokenEnded,
  forbidden: "the token, or your own role, does not allow it",
  reauthenticate: refused,
  password_sign_in_off: refused,
  cross_origin: refused,
  workspaces_by_admins: refused,
  workspaces_not_let_in: refused,
  not_found: "what it was about was gone, or out of the token's reach",
  unknown_route: "this server does not know what the program asked for",
  method_not_allowed: refused,
  conflict: "it did not fit what was there by then",
  already_done: "it was made before, by the same request",
  email_taken: refused,
  slug_taken: refused,
  workspace_limit: refused,
  last_owner: "the workspace would have been left without an owner",
  last_admin: refused,
  last_full_access: "nobody would have been left with full access",
  inherited_access_is_wider: "the page would have been open to more people, not fewer",
  access_would_change: "it would have changed who can see the page, and nobody had agreed to that",
  would_be_public:
    "anybody could have read the page by a public link, and only a person can agree to that",
  page_trashed: "the page, or the place it was to go to, was in the trash",
  title_changed: "the page had another title by then than the program expected",
  value_changed: "the page had another value there by then than the program expected",
  too_many_pages: "the page has too many pages below it to go to another space in one step",
  parent_trashed: "the place the page was in is in the trash",
  page_damaged: "what was on the page could not be read any more",
  body_changed: "the page had been changed since the program read it",
  import_running: "an import was still running",
  not_your_import: refused,
  link_invalid: refused,
  payload_too_large: "the program sent too much at once",
  quota_exceeded: "the workspace had no room for it",
  page_busy: "too much was happening on the page",
  still_fetching: "a file for it had not come yet",
  search_too_broad: "it matched too much to look through",
  rate_limited: "the program asked too often",
  internal: "the server failed",
  outcome_unknown: "no answer came in time",
  unavailable: "the server could not reach its database",
};

/** What became of a change, as a line says it. */
export type Became = "done" | "not_done" | "not_known";

export function becameOf(outcome: ActivityOutcome): Became {
  switch (outcome.kind) {
    case "done":
      return "done";
    case "refused":
      // The one refusal that does not say "nothing happened".
      return outcome.code === "outcome_unknown" ? "not_known" : "not_done";
    case "unknown":
      return "not_known";
  }
}

/**
 * What a program did, after its token's name. Only a change that was made is said as made: the
 * sentence is read before the badge below it.
 */
export const deedWords: Record<Became, (deed: Deed) => string> = {
  done: ({ did }) => did,
  not_done: ({ to }) => `tried to ${to}`,
  not_known: ({ to }) => `set out to ${to}`,
};

/** What is said about an outcome that is not simply "done", or `null` for one that is. */
export interface OutcomeWords {
  badge: string;
  text: string;
}

const unknown: OutcomeWords = {
  badge: "Outcome unknown",
  text: "Nobody knows whether this was done: no answer about it was written down. Look at what it was about.",
};

export function outcomeWords(outcome: ActivityOutcome): OutcomeWords | null {
  if (outcome.kind === "refused" && becameOf(outcome) === "not_done") {
    return { badge: "Not done", text: `It was not done: ${reasons[outcome.code]}.` };
  }
  return outcome.kind === "done" ? null : unknown;
}

/**
 * How often a program tried, for a change that its token did not allow: the server counts the
 * refusals of one hour that are alike into one line. `null` for a line about one change.
 */
export function triedWords({ attempts }: { attempts: number }): string | null {
  return attempts > 1 ? `It tried this ${attempts.toLocaleString()} times within an hour.` : null;
}

const days = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeZone: "UTC" });

/** A day as the server counts them, in UTC, written for people. */
export function formatDay(day: Day): string {
  return days.format(new Date(`${day}T00:00:00Z`));
}

/** "900 pages", "1 page" */
export function counted(count: number, one: string, many: string): string {
  return `${count.toLocaleString()} ${count === 1 ? one : many}`;
}

/** What a program read on one day: "read 900 pages and searched 12 times". */
export function readWords({ pages, searches }: { pages: number; searches: number }): string {
  const read = pages > 0 ? `read ${counted(pages, "page", "pages")}` : null;
  const searched = searches > 0 ? `searched ${counted(searches, "time", "times")}` : null;
  return [read, searched].filter((part) => part !== null).join(" and ");
}

import { errorCode, errorMessage, ApiError } from "@/api/errors";
import type { AiLookup, AiTurnFailure, AiTurnState } from "@/api/types";
import { momentOf } from "@/lib/from-now";

/** Why a question got no answer, and what to do about it. */
const failures: Record<AiTurnFailure, string> = {
  not_reached: "The language model did not answer, or not in time.",
  key_refused: "The provider of the language model refused the key of this server.",
  no_credit: "The account at the provider of the language model has nothing left.",
  busy: "The language model has too much to do right now. Try again in a minute.",
  model_unknown: "The provider does not know the language model that is chosen here.",
  too_long: "This is more than the language model can read at once. Begin a new conversation.",
  bad_answer: "The language model answered with something that makes no sense.",
  signed_out: "You were signed out while it was answering.",
  switched_off: "The assistant was switched off or changed while it was answering.",
  limit_too_small:
    "One question needs more than there is for a whole day here. An admin of this server can raise the limit.",
  not_agreed: "You took your agreement back while it was answering.",
  other: "The language model could not answer this.",
};

export const failureWords = (why: AiTurnFailure): string => failures[why];

/** Those that an admin of the server can do something about. */
const forAdmins: ReadonlySet<AiTurnFailure> = new Set<AiTurnFailure>([
  "not_reached",
  "key_refused",
  "no_credit",
  "model_unknown",
  "limit_too_small",
  "other",
]);

export const isForAdmins = (state: AiTurnState): boolean =>
  state.state === "failed" && forAdmins.has(state.why);

/** How a question ended that has no whole answer. `null` for one that has, or is on its way to it. */
export function endWords(state: AiTurnState): string | null {
  switch (state.state) {
    case "running":
    case "done":
      return null;
    case "stopped":
      return "Stopped.";
    case "cut_off":
      return "The answer got too long, and ends here.";
    case "declined":
      return "The language model would not answer this.";
    case "over_limit":
      return `You or this workspace have used what there is for a day. You can ask again after ${momentOf(state.resets_at)}.`;
    case "failed":
      return failures[state.why];
    case "interrupted":
      return "The server stopped while it was answering.";
  }
}

/** What the model is looking up, for whoever waits. */
export function lookupWords(lookup: AiLookup): string {
  switch (lookup.at) {
    case "search":
      return `Searched for “${lookup.words}”`;
    case "page":
      return lookup.page.kind === "readable"
        ? `Read ${lookup.page.title === "" ? "a page without a title" : `“${lookup.page.title}”`}`
        : "Read a page";
    case "spaces":
      return "Looked at the spaces";
    case "tags":
      return "Looked at the tags";
    case "recent":
      return "Looked at the latest pages";
  }
}

const HOUR = 60 * 60;

/** Why a question was not taken. */
export function refusalWords(error: unknown): string {
  if (error instanceof ApiError && errorCode(error) === "rate_limited") {
    const wait = error.retryAfter ?? 0;
    if (wait < 60) return "You are asking very often. Try again in a minute.";
    const until =
      wait < HOUR
        ? `${String(Math.ceil(wait / 60))} minutes`
        : `${String(Math.ceil(wait / HOUR))} hours`;
    return `You or this workspace have used what there is for a day. You can ask again in ${until}.`;
  }
  return errorMessage(error);
}

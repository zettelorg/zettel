import { ApiError, behaviourOf, errorCode } from "@/api/errors";
import { unknownOutcome } from "@/api/outcome";
import { problemOf, type FormWords, type OwnWords, type Problem } from "@/api/form-problem";
import type { ApiErrorCode } from "@/api/types";

/**
 * For the `meta` of every mutation on these screens: whatever comes of it is said where the
 * person is looking, in a dialog, next to a field or above the list, and so not in a toast as
 * well. Only a session that has ended is still the sign-in dialog's.
 */
export const shownHere = { handles: "form" } as const;

/** The refusals a screen has its own words for, each with what to do next. */
export interface Refusals {
  /** The screen's own sentence for `error`, or `null` when it has none. */
  explain(error: unknown): string | null;
}

/** Refusals whose sentences name somebody or something that is known only on the screen. */
export interface RefusalsAbout<About> {
  /** The same refusals, with `what` they are about filled in. */
  about(what: About): Refusals;
}

/**
 * A sentence for a code. `field` is the part of the request the server named, or `null`: the one
 * way to tell two refusals with the same code apart.
 */
type Sentence<About> = (what: About, field: string | null) => string;

function fieldOf(error: unknown): string | null {
  return error instanceof ApiError ? (error.body?.field ?? null) : null;
}

/** `refusalsAbout<string>(["last_owner", (workspace) => `${workspace} needs an owner.`])` */
export function refusalsAbout<About>(
  ...entries: readonly (readonly [ApiErrorCode, Sentence<About>])[]
): RefusalsAbout<About> {
  const sentences = new Map(entries);
  return {
    about: (what) => ({
      explain: (error) => {
        const code = errorCode(error);
        const sentence = code === null ? undefined : sentences.get(code);
        return sentence?.(what, fieldOf(error)) ?? null;
      },
    }),
  };
}

/** `refusals(["last_owner", "Make someone else an owner first."])` */
export function refusals(...entries: readonly (readonly [ApiErrorCode, string])[]): Refusals {
  return refusalsAbout(...entries.map(([code, text]) => [code, () => text] as const)).about(null);
}

const none = refusals();

/** The screen's sentence for this failure, in the form the shared reading of a failure takes. */
function ownWords(error: unknown, known: Refusals): OwnWords {
  const own: OwnWords = {};
  const code = errorCode(error);
  const sentence = known.explain(error);
  if (code !== null && sentence !== null) own[code] = sentence;
  return own;
}

/** How a form reads a failed request, and what it says when the answer never came. */
export interface ProblemWords<Input extends string> extends Pick<
  FormWords<Input>,
  "inputs" | "about"
> {
  /**
   * The whole sentence for an answer that never came, where the form can name what it was about:
   * the `lost` of its change. Without it the sentence names nothing.
   */
  unknown?: string | undefined;
}

/** What the server said when it refused, in the words of the screen where it has some. */
function refusalIn<Input extends string>(
  error: unknown,
  words: Pick<FormWords<Input>, "inputs" | "about">,
  known: Refusals,
): Problem<Input> | null {
  if (error == null || behaviourOf(error) === "sign_in") return null;
  return problemOf(error, { ...words, own: ownWords(error, known) });
}

/**
 * What a form shows of a failed request, and at which of its inputs: the screen's own sentence
 * where it has one, the server's otherwise. When no answer came, or the server broke over it,
 * nobody knows whether it was done: the form says that, and never to try again, which would do
 * it twice. `null` while nothing failed, and for a session that has ended, which the sign-in
 * dialog says.
 */
export function problemIn<Input extends string>(
  error: unknown,
  { unknown, ...words }: ProblemWords<Input>,
  known: Refusals = none,
): Problem<Input> | null {
  const lost = unknownOutcome(error);
  if (lost !== null) return { at: "form", message: unknown ?? lost };
  return refusalIn(error, words, known);
}

const SIGN_IN_FIRST = "Sign in again, then try once more.";

/**
 * One sentence about a request that was refused, for a dialog or a line above a list. Whoever
 * says it has looked first whether an answer came at all.
 */
export function said(error: unknown, known: Refusals = none): string {
  return refusalIn<never>(error, { inputs: {} }, known)?.message ?? SIGN_IN_FIRST;
}

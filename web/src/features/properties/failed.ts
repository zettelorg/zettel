import { behaviourOf, errorCode, errorMessage } from "@/api/errors";
import { wasRefused } from "@/api/outcome";
import type { PropertyValue } from "@/api/types";
import { showToast } from "@/ui";

import type { Change, WhyNot } from "./change";
import { plainText } from "./format";

/** The screen is gone that would show it. */
export const sayAway = ({ next }: Change) =>
  showToast({
    title: "A value was not saved",
    description: `“${plainText(next)}” is kept in this browser, and is there again when you open its page.`,
    tone: "danger",
    timeout: 0,
  });

/** Whether the server was asked and said no to these changes, so that each can be tried by itself. */
export const isAboutThem = (error: unknown): boolean =>
  wasRefused(error) && behaviourOf(error) !== "sign_in" && errorCode(error) !== "rate_limited";

/** Why a change is not stored. `look` says what is in its cell now, for one that somebody else has been before. */
export async function whyNot(
  error: unknown,
  look?: () => Promise<PropertyValue | null>,
): Promise<WhyNot> {
  const code = errorCode(error);
  if (look !== undefined && (code === "value_changed" || code === "title_changed")) {
    const theirs = await look().catch(() => undefined);
    return theirs === undefined
      ? { is: "refused", why: "Somebody else has changed it." }
      : { is: "taken", theirs };
  }
  return wasRefused(error) ? { is: "refused", why: errorMessage(error) } : { is: "lost" };
}

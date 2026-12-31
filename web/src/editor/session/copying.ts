import { useState } from "react";

import { copyOutcome, copyText, type CopyOutcome } from "@/lib/clipboard";

/** How a try to copy went. `selected` and `marked`: the browser gave no clipboard, as without HTTPS. */
export type Copied = CopyOutcome | "marked";

export const copiedWords: Record<Copied, string> = {
  ...copyOutcome,
  // A phone has no such keys. Its own menu over marked text has "Copy".
  marked: "The text is marked. Hold a finger on it, and choose Copy.",
};

const refused = (): Copied =>
  window.matchMedia("(pointer: coarse)").matches ? "marked" : "selected";

/**
 * Copies text when asked, and says how that went. Where the button cannot copy, `select` marks the
 * text on screen for the keys, or the menu, that can.
 */
export function useCopying(select: () => void): {
  outcome: Copied;
  copy: (text: string) => Promise<void>;
} {
  const [outcome, setOutcome] = useState<Copied>("none");
  const copy = async (text: string) => {
    const copied = await copyText(text);
    if (!copied) select();
    setOutcome(copied ? "copied" : refused());
  };
  return { outcome, copy };
}

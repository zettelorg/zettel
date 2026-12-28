import { parseText } from "../api/boundary";
import type { Block, BlockChange, Editor, Inline, KeptVersion, PageVersion } from "../api/types";
import { testId, testTime } from "./ids";
import { ana, ben } from "./sharing";

/**
 * Versions of a page and what is different in them, as the server sends them. For the history of
 * a page, and for whatever else draws blocks to be read.
 */

export const words = (text: string): Inline[] => [{ type: "text", text, marks: [] }];

/** A paragraph that says `text`. */
export const aBlock = (text: string, indent = 0): Block => ({
  id: null,
  indent,
  content: { type: "paragraph", text: words(text) },
});

export const same = (text: string): BlockChange => ({ change: "same", block: aBlock(text) });
export const added = (text: string): BlockChange => ({ change: "added", block: aBlock(text) });
export const removed = (text: string): BlockChange => ({ change: "removed", block: aBlock(text) });
export const moved = (text: string): BlockChange => ({ change: "moved", block: aBlock(text) });
export const changed = (before: string, after: string): BlockChange => ({
  change: "changed",
  before: aBlock(before),
  after: aBlock(after),
});

export const byAna: Editor = { person: { user_id: ana, display_name: "Ana" }, through: null };
export const byBen: Editor = { person: { user_id: ben, display_name: "Ben" }, through: null };
/** What an AI assistant wrote with a token of Ana's that she called "Claude". */
export const throughClaude: Editor = {
  person: { user_id: ana, display_name: "Ana" },
  through: { kind: "mcp", token: "Claude" },
};

/** Version `n` of "Plan": kept on 2 November 2026, `n` hours after nine, written by Ana. */
export function aVersion(n: number, changes: Partial<KeptVersion> = {}): KeptVersion {
  return {
    id: testId("VersionId", n),
    at: testTime(`2026-11-02T${String(9 + (n % 12)).padStart(2, "0")}:00:00Z`),
    name: null,
    cause: "auto",
    title: "Plan",
    change: "edited",
    contributors: [byAna],
    letters_more: 12,
    ...changes,
  };
}

/** A state of the text of a page, as the server names one: `digit` 48 times. */
export function aPageVersion(digit: string): PageVersion {
  const version = parseText("PageVersion", digit.repeat(48));
  if (version === null) throw new Error(`"${digit}" is no hex digit`);
  return version;
}

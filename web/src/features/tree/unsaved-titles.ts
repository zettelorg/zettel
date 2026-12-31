import { fitted, onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";
import type { PageId, PageTitle } from "@/api/types";
import { dropDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";
import { showToast } from "@/ui";

/**
 * A title that was typed and that the server does not have, as it is kept in this browser
 * (`lib/drafts.ts`), one for each page. The field of the page and the field in the tree keep it
 * under the same name, so that what was typed in one of them is not lost to the other.
 */
export interface UnsavedTitle {
  /** As it was typed, white space and all. */
  title: PageTitle;
  /**
   * The titles of the page that whoever typed it knew of, and those that were sent and may still
   * arrive. Any other title that stands there is somebody else's: it is never replaced unasked.
   */
  known: readonly PageTitle[];
  /** One that was there before it and that its field did not show. It comes back once this one is saved or given up. */
  hidden?: UnsavedTitle | undefined;
}

const nameOf = (page: PageId) => `title-draft:${page}` as const;

function read(kept: unknown): UnsavedTitle | null {
  const [title, known] = [partOf(kept, "title"), partOf(kept, "known")];
  if (typeof title !== "string" || !Array.isArray(known)) return null;
  return {
    title: fitted(onOneLine(title), PAGE_TITLE_MAX).text,
    known: known.filter((one) => typeof one === "string"),
    hidden: read(partOf(kept, "hidden")) ?? undefined,
  };
}

/** What is kept for the page, read as nothing more than what it is: text that anybody can have edited. */
export const keptTitle = (page: PageId): UnsavedTitle | null => read(keptDraft(nameOf(page)));

/**
 * Keeps it, and one that is hidden behind the one before with it. A browser with no room for it says so by itself: see
 * `whenUnkept`.
 */
export function keepTitle(page: PageId, unsaved: UnsavedTitle): void {
  keepDraft(nameOf(page), { ...unsaved, hidden: unsaved.hidden ?? keptTitle(page)?.hidden });
}

/** As many titles as the server takes with a new one. */
const MOST_KNOWN = 20;

/**
 * What a new title for a page that is called `title` may replace: that one, and what was known
 * of when an unsaved one was typed, if nobody else has named the page since.
 */
export function knownWith(page: PageId, title: PageTitle): readonly PageTitle[] {
  const kept = keptTitle(page);
  const isOurs = kept !== null && [...kept.known, kept.title.trim()].includes(title);
  return [...new Set([...(isOurs ? kept.known : []), title])].slice(-MOST_KNOWN);
}

/** The page has the title, or the person gave it up. One that it hid is there again. */
export function dropTitle(page: PageId): void {
  const hidden = keptTitle(page)?.hidden;
  if (hidden === undefined) dropDraft(nameOf(page));
  else keepDraft(nameOf(page), hidden);
}

/** The page has `title` now. One that was typed after it is still to come, and stays kept. */
export function savedTitle(page: PageId, title: PageTitle): void {
  if (keptTitle(page)?.title.trim() === title) dropTitle(page);
}

export const quoted = (title: PageTitle): string =>
  title === "" ? "no title at all" : `“${title}”`;

/** Copies what somebody has typed and has no field for any more, and says `done` once it is copied. */
export async function copyTyped(text: string, done: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    showToast({ title: done });
  } catch {
    // The browser refuses, as one does on a page that is not served over HTTPS: the text is
    // put where it can be marked and copied by hand.
    showToast({ title: "Copy it from here", description: text, timeout: 0 });
  }
}

export const copyTitle = (text: string): Promise<void> => copyTyped(text, "Title copied");

/**
 * Where such a title is, for the end of what is said of it. The page may be gone or closed to the
 * person, now or by the time that they look: its address then shows the title in place of the page.
 */
export const KEPT_HERE =
  "It is kept in this browser, and is there again at the address of the page.";

/**
 * Says that a title which has no field any more was not saved, or may not be: with what was typed,
 * `why`, and a way to copy it. What was typed is never dropped without a word: this stays until
 * it is dismissed.
 */
export function sayUnsavedTitle(what: string, typed: PageTitle, why: string): void {
  showToast({
    title: what,
    description: `You typed ${quoted(typed)}. ${why}`.trimEnd(),
    tone: "danger",
    timeout: 0,
    ...(typed !== "" && { action: { label: "Copy title", onClick: () => void copyTitle(typed) } }),
  });
}

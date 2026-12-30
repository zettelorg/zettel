import type { PageNode, PageWas, TokenActivity } from "@/api/types";
import { quoted } from "@/features/tree";

import type { Around } from "./activity-around";
import { undoWords } from "./activity-words";
import { deedOf } from "./operations";

/** What is known about what a page was called before a program changed that, for putting it back. */
export type Renamed =
  /** The line is about something else, or the change was not made. */
  | { was: "no_rename" }
  /**
   * Nothing is known: the page is gone or closed to the person, the program asked for what was there already, or
   * the line is from before it was written down.
   */
  | { was: "not_known" }
  /**
   * `page` is the page to put it back on, or `null` when it is called that again already, or cannot
   * be changed: it is in the trash.
   */
  | { was: "known"; before: PageWas; back: boolean; page: PageNode | null };

const isSame = (one: readonly string[], other: readonly string[]) =>
  one.length === other.length && one.every((name, at) => name === other[at]);

/** Whether a page is called again what it was called, as far as that was changed. */
function isBack({ title, icon, other_names }: PageWas, node: PageNode): boolean {
  return (
    (title === undefined || title === node.title) &&
    (icon === undefined || icon === (node.icon ?? "")) &&
    (other_names === undefined || isSame(other_names, node.other_names))
  );
}

export function renamedOf(entry: TokenActivity, around: Around): Renamed {
  if (deedOf(entry.operation).undo !== "put_back" || entry.outcome.kind !== "done") {
    return { was: "no_rename" };
  }
  const named = around.nameOf(entry.subject);
  if (entry.was === null || named.known !== "yes") return { was: "not_known" };
  const back = isBack(entry.was, named.node);
  const page = back || named.trashed ? null : named.node;
  return { was: "known", before: entry.was, back, page };
}

const all = new Intl.ListFormat("en", { type: "conjunction" });

/** What was there, as it reads after "Before, it had". */
function hadWords({ title, icon, other_names: names }: PageWas): string {
  const parts: string[] = [];
  if (title !== undefined) parts.push(title === "" ? "no title" : `the title ${quoted(title)}`);
  if (icon !== undefined) parts.push(icon === "" ? "no icon" : `the icon ${icon}`);
  if (names?.length === 0) parts.push("no other names");
  else if (names !== undefined) parts.push(`the other names ${names.map(quoted).join(", ")}`);
  return all.format(parts);
}

/** What a line says about the way back, or `null` when there is nothing to say. */
export function aboutRename(renamed: Renamed): string | null {
  switch (renamed.was) {
    case "no_rename":
    case "not_known":
      return null;
    case "known": {
      const before = `Before, it had ${hadWords(renamed.before)}`;
      if (renamed.back) return `${before}, and it has that again.`;
      return renamed.page === null ? `${before}.` : `${before}. ${undoWords.put_back}`;
    }
  }
}

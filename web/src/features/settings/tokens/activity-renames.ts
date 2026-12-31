import type { PageNode, PageWas, TokenActivity } from "@/api/types";
import { quoted } from "@/features/tree";

import type { Around } from "./activity-around";
import { MAY_NOT, mayUndo } from "./activity-may";
import { undoWords } from "./activity-words";
import { deedOf } from "./operations";
import type { Named } from "./page-names";

/**
 * What became of something that a program changed: it is as the program made it, it is again what it
 * was before, or somebody has made something else of it since. Only the first is ever put back: what
 * somebody has written is not taken away for it.
 */
type Standing = "as_made" | "back" | "changed_since";

/** The title, the icon or the other names of a page, of which a program changed one or more. */
interface Changed {
  standing: Standing;
  /** What the page had before the change, as it reads after "it had". */
  had: string;
  /** The same for what it has now. */
  has: string;
  /** What puts it back, and says what may be replaced by it. */
  undo: PageWas;
}

/** Whether the person can put something back now, and what that is. */
type Way =
  | { is: "open"; page: PageNode; undo: PageWas }
  /** All of it is as it was before, or was changed again since. */
  | { is: "nothing_left" }
  | { is: "in_trash" }
  /** They may read the page and no longer change it. */
  | { is: "not_allowed" };

/** What is known about what a page was called before a program changed that, for putting it back. */
export type Renamed =
  /** The line is about something else, or the change was not made. */
  | { was: "no_rename" }
  /**
   * Nothing is known: the page is gone or closed to the person, the program asked for what was there already, or
   * the line is from before it was written down.
   */
  | { was: "not_known" }
  | { was: "known"; changed: readonly Changed[]; way: Way };

const isSame = (one: readonly string[], other: readonly string[]) =>
  one.length === other.length && one.every((name, at) => name === other[at]);

function standingOf(
  before: readonly string[],
  made: readonly string[],
  now: readonly string[],
): Standing {
  if (isSame(before, now)) return "back";
  return isSame(made, now) ? "as_made" : "changed_since";
}

const titleWords = (title: string) => (title === "" ? "no title" : `the title ${quoted(title)}`);
const iconWords = (icon: string) => (icon === "" ? "no icon" : `the icon ${icon}`);
const namesWords = (names: readonly string[]) =>
  names.length === 0 ? "no other names" : `the other names ${names.map(quoted).join(", ")}`;

function titleOf({ title, expected_titles }: PageWas, node: PageNode): Changed[] {
  if (title === undefined || expected_titles === undefined) return [];
  const standing = standingOf([title], expected_titles, [node.title]);
  const undo = { title, expected_titles };
  return [{ standing, had: titleWords(title), has: titleWords(node.title), undo }];
}

function iconOf({ icon, expected_icon }: PageWas, node: PageNode): Changed[] {
  if (icon === undefined || expected_icon === undefined) return [];
  const now = node.icon ?? "";
  const standing = standingOf([icon], [expected_icon], [now]);
  return [{ standing, had: iconWords(icon), has: iconWords(now), undo: { icon, expected_icon } }];
}

function namesOf({ other_names, expected_other_names }: PageWas, node: PageNode): Changed[] {
  if (other_names === undefined || expected_other_names === undefined) return [];
  const standing = standingOf(other_names, expected_other_names, node.other_names);
  const undo = { other_names, expected_other_names };
  return [{ standing, had: namesWords(other_names), has: namesWords(node.other_names), undo }];
}

function wayOf(
  changed: readonly Changed[],
  { node, trashed }: Extract<Named, { known: "yes" }>,
): Way {
  const left = changed.filter(({ standing }) => standing === "as_made");
  if (left.length === 0) return { is: "nothing_left" };
  if (trashed) return { is: "in_trash" };
  if (!mayUndo("put_back", node)) return { is: "not_allowed" };
  const undo = left.reduce<PageWas>((all, one) => ({ ...all, ...one.undo }), {});
  return { is: "open", page: node, undo };
}

export function renamedOf(entry: TokenActivity, around: Around): Renamed {
  if (deedOf(entry).undo !== "put_back" || entry.outcome.kind !== "done") {
    return { was: "no_rename" };
  }
  const named = around.nameOf(entry.subject);
  if (entry.was === null || named.known !== "yes") return { was: "not_known" };
  const { was } = entry;
  const changed = [titleOf, iconOf, namesOf].flatMap((of) => of(was, named.node));
  return { was: "known", changed, way: wayOf(changed, named) };
}

const all = new Intl.ListFormat("en", { type: "conjunction" });

/** What follows when all that the program changed is as it made it, and when only some of it is. */
const wayWords: Record<Way["is"], { ofAll: string; ofTheRest: string }> = {
  open: {
    ofAll: ` ${undoWords.put_back}`,
    ofTheRest: " Put back leaves that, and undoes the rest.",
  },
  nothing_left: { ofAll: "", ofTheRest: "" },
  in_trash: { ofAll: "", ofTheRest: "" },
  not_allowed: { ofAll: ` ${MAY_NOT}`, ofTheRest: ` ${MAY_NOT}` },
};

/** What a line says about the way back, or `null` when there is nothing to say. */
export function aboutRename(renamed: Renamed): string | null {
  switch (renamed.was) {
    case "no_rename":
    case "not_known":
      return null;
    case "known": {
      const { changed, way } = renamed;
      const before = `Before, it had ${all.format(changed.map(({ had }) => had))}`;
      if (changed.every(({ standing }) => standing === "back"))
        return `${before}, and it has that again.`;
      const since = changed.filter(({ standing }) => standing === "changed_since");
      const { ofAll, ofTheRest } = wayWords[way.is];
      if (since.length === 0) return `${before}.${ofAll}`;
      const now = `It was changed again since, and has ${all.format(since.map(({ has }) => has))} now.`;
      return `${before}. ${now}${ofTheRest}`;
    }
  }
}

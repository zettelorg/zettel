import type {
  CommentAuthor,
  EditedThrough,
  Editor,
  KeptVersion,
  MarkdownLoss,
  Timestamp,
  VersionCause,
  VersionChange,
} from "@/api/types";
import { momentOf } from "@/lib/from-now";

/**
 * What a program is called that wrote for somebody: the name its owner gave the token, where the
 * reader may know it.
 */
export function programName(through: EditedThrough): string {
  switch (through.kind) {
    case "rest":
      return through.token ?? "a script";
    case "mcp":
      return through.token ?? "an AI assistant";
    case "import":
      return "an import";
  }
}

/** "Ana", or "Ana through Claude" for what a program wrote with her token. */
export function editorName({ person, through }: Editor): string {
  const name = person.display_name;
  return through === null ? name : `${name} through ${programName(through)}`;
}

/**
 * Who last edited a page, without the time: "Last edited by Ana", "Last edited by Ana through
 * Claude", "Imported by Ana", and "Last edited" where nobody knows who it was.
 */
export function lastEditedBy(editor: Editor | null): string {
  if (editor === null) return "Last edited";
  if (editor.through?.kind === "import") return `Imported by ${editor.person.display_name}`;
  return `Last edited by ${editorName(editor)}`;
}

/** Everybody who worked on a version, in one line. Empty when nobody is known. */
export function contributorNames(contributors: readonly Editor[]): string {
  return contributors.map(editorName).join(", ");
}

/**
 * Why a version was kept, where it was for more than the passing of time: it holds what was on the
 * page right before something happened to all of it.
 */
export const causeWords: Record<VersionCause, string | null> = {
  auto: null,
  before_restore: "Before a restore",
  before_replace: "Before a program replaced the text",
  before_restart: "Before the page was stored anew",
};

/**
 * What a version began with, where that was more than somebody typing. People may have typed
 * after it.
 */
export const changeWords: Record<VersionChange, string | null> = {
  edited: null,
  restored: "After a restore",
  replaced: "After a program replaced the text",
  restarted: "After the page was stored anew",
};

const times = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });
const days = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });
const otherYears = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });

/** "14:02" */
export const timeOf = (at: Timestamp): string => times.format(new Date(at));

const dayStart = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());

/** A name for each day, the same for every time of it: versions of one day stand under one. */
export function dayOf(at: Timestamp, now: Timestamp): string {
  const [then, today] = [new Date(at), new Date(now)];
  const apart = Math.round((dayStart(today).getTime() - dayStart(then).getTime()) / 86_400_000);
  if (apart === 0) return "Today";
  if (apart === 1) return "Yesterday";
  return (then.getFullYear() === today.getFullYear() ? days : otherYears).format(then);
}

/** How a version is called in a sentence: by its name, or by when it was kept. */
export function called(version: Pick<KeptVersion, "name" | "at">): string {
  return version.name === null
    ? `the version of ${momentOf(version.at)}`
    : `“${version.name}”, the version of ${momentOf(version.at)}`;
}

const whole = new Intl.NumberFormat();

/** How much longer or shorter the text got: "+120", "−40". Nothing where nobody has counted. */
export function lettersMore(letters: number | null): { short: string; full: string } | null {
  if (letters === null || letters === 0) return null;
  const count = whole.format(Math.abs(letters));
  const unit = Math.abs(letters) === 1 ? "letter" : "letters";
  return letters > 0
    ? { short: `+${count}`, full: `${count} ${unit} more` }
    : { short: `\u2212${count}`, full: `${count} ${unit} fewer` };
}

/** What a restore could not bring back. The server says only these two of it. */
const losses: Partial<Record<MarkdownLoss, string>> = {
  comment: "Comments that are no longer on the page were not brought back.",
  unknown_block: "A block that this version of Zettel does not know came back as plain text.",
};

export function lossWords(lost: readonly MarkdownLoss[]): string {
  return lost.flatMap((loss) => losses[loss] ?? []).join(" ");
}

/** " through Claude" for what a program wrote with somebody's token, such as a comment. */
export const throughOf = (by: CommentAuthor): string =>
  by.kind === "person" && by.through !== null ? ` through ${programName(by.through)}` : "";

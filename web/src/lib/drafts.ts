import { onErase } from "./erasers";
import { readStored, storedNames, writeStored, type Area } from "./storage";

/**
 * What somebody has typed and the server does not have yet: the one way to keep it in this
 * browser. It is there again after a reload, after a dialog was closed and after a request that
 * failed, and it is gone with everything else of the person at sign-out (`writeStored`).
 *
 * Where the browser keeps nothing, because its storage is blocked or full, a draft is kept as long
 * as the app is open.
 *
 * Never for a secret: no password, no key and no token is written down here. A field for one gives
 * a `SecretText`, which is no text.
 */

/** Every kind of draft there is, and how long it lasts: until sign-out, or as long as its tab. */
const areas = {
  /** The quick note. There is one. */
  "capture-draft": "localStorage",
  /** The words of a comment, by where they were written. */
  "comment-draft": "localStorage",
  /** The title of a page, by the page. */
  "title-draft": "localStorage",
  /** What is typed into a form, by the form and what it is about. */
  "form-draft": "localStorage",
  /**
   * Words of a page that were not stored when its tab went. They are of one tab: the page may be
   * open in another one, which has its own and still sends them.
   */
  "text-draft": "sessionStorage",
  /** Changes that were sent and never answered, by which a second try is known: `api/named-once.ts`. */
  "unanswered-changes": "localStorage",
} as const satisfies Record<string, Area>;

/** Kinds of which there is one. */
type Single = "capture-draft" | "unanswered-changes";
/** Kinds of which there are many, each with a name of its own. */
type Several = Exclude<keyof typeof areas, Single>;

/** What a draft is kept under: its kind, and which one of them. */
export type DraftName = Single | `${Several}:${string}`;

const kinds = Object.entries(areas);

const areaOf = (name: DraftName): Area =>
  kinds.find(([kind]) => name === kind || name.startsWith(`${kind}:`))?.[1] ?? "localStorage";

/** What the browser did not keep, by its name. */
const unkept = new Map<DraftName, string>();
const forget = () => {
  unkept.clear();
  isSaid = false;
};

/** Whether the person knows by now that the browser keeps nothing. */
let isSaid = false;
let sayUnkept: () => void = () => undefined;

/**
 * Who tells the person that their browser has no room for what they type, which is then only in the
 * open tab. It is said once, and again only after something was kept in between.
 */
export function whenUnkept(say: () => void): void {
  sayUnkept = say;
}

const read = (name: DraftName): string | null => unkept.get(name) ?? readStored(name, areaOf(name));

/**
 * What is kept under the name, as it was written down, or `null` without anything. Whoever reads
 * it holds it against rules of their own first: another version of the app may have written it.
 */
export function keptDraft(name: DraftName): unknown {
  const raw = read(name);
  if (raw === null) return null;
  try {
    const kept: unknown = JSON.parse(raw);
    return kept;
  } catch {
    return null;
  }
}

/**
 * Where a draft is now. `in_tab`: the browser did not take it, and a reload loses it. An older one
 * that it did take is still there, and what comes back after a reload is that one.
 */
export type Kept = "in_browser" | "in_tab";

/** Keeps what was typed, in place of what was kept under the name before. */
export function keepDraft(name: DraftName, typed: object): Kept {
  const raw = JSON.stringify(typed);
  writeStored(name, raw, areaOf(name));
  if (readStored(name, areaOf(name)) === raw) {
    unkept.delete(name);
    isSaid = false;
    return "in_browser";
  }
  unkept.set(name, raw);
  onErase(forget);
  if (!isSaid) sayUnkept();
  isSaid = true;
  return "in_tab";
}

/** The server has it, or the person gave it up: it is kept no longer. */
export function dropDraft(name: DraftName): void {
  unkept.delete(name);
  writeStored(name, null, areaOf(name));
}

/** Whether something is kept under the name. */
export const hasDraft = (name: DraftName): boolean => read(name) !== null;

/** Which ones of a kind are kept, by what stands after the kind in their names. */
export function draftsOf(kind: Several): string[] {
  const start = `${kind}:`;
  const names = [...storedNames(start, areas[kind]), ...unkept.keys()];
  return [...new Set(names)].flatMap((name) =>
    name.startsWith(start) ? [name.slice(start.length)] : [],
  );
}

/** A part of what was kept, whatever it is. */
export const partOf = (kept: unknown, name: string): unknown =>
  typeof kept === "object" && kept !== null
    ? Object.entries(kept).find(([key]) => key === name)?.[1]
    : undefined;

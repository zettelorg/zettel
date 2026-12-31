import { parseId } from "@/api/boundary";
import type {
  EarlierFolderChoice,
  ImportId,
  ParentRef,
  Timestamp,
  UnlinkedChoice,
} from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

/**
 * What somebody has chosen for an import that waits to be started: kept in this browser, so that
 * leaving the screen, or loading it anew, does not quietly put back what they had declined. Each
 * import has its own, since one can wait in every workspace. They go with the person's data when
 * they sign out, with the import when it is over, and when the server would have dropped it.
 */
export interface Choices {
  /** The labels that are not to become tags. Every other one does, also one that is new. */
  unticked: readonly string[];
  unlinked: UnlinkedChoice;
  /** Where the pages go, or `null` while the person has not chosen. */
  parent: ParentRef | null;
  /** Whether it goes on with an earlier import, or `null` while the server's proposal is what counts. */
  folder: EarlierFolderChoice | null;
}

const NAME = "import-choices";

export const noChoices: Choices = { unticked: [], unlinked: "append", parent: null, folder: null };

/** What is kept of one import: its choices, and until when the server keeps the upload. */
interface Kept {
  choices: Choices;
  /** In milliseconds. After that the import is gone, and nothing is left to choose for it. */
  until: number;
}

/** A place as it is kept: what it is, and its id as text. */
function placeOf(kept: unknown): ParentRef | null {
  if (typeof kept !== "object" || kept === null || !("in" in kept) || !("id" in kept)) return null;
  const id = typeof kept.id === "string" ? kept.id : undefined;
  if (kept.in === "space") {
    const space_id = parseId("SpaceId", id);
    return space_id === null ? null : { in: "space", space_id };
  }
  const page_id = kept.in === "page" ? parseId("PageId", id) : null;
  return page_id === null ? null : { in: "page", page_id };
}

function folderOf(kept: unknown): EarlierFolderChoice | null {
  return kept === "go_on" || kept === "as_new" ? kept : null;
}

/** One import's entry, read as nothing more than what it is: text that anybody can have edited. */
function keptOf(entry: unknown): Kept | null {
  if (typeof entry !== "object" || entry === null) return null;
  const until = "until" in entry && typeof entry.until === "number" ? entry.until : null;
  if (until === null) return null;
  const unticked = "unticked" in entry && Array.isArray(entry.unticked) ? entry.unticked : [];
  return {
    until,
    choices: {
      unticked: unticked.filter((name) => typeof name === "string"),
      unlinked: "unlinked" in entry && entry.unlinked === "leave" ? "leave" : "append",
      parent: "parent" in entry ? placeOf(entry.parent) : null,
      folder: "folder" in entry ? folderOf(entry.folder) : null,
    },
  };
}

/** Everything that is kept, by the id of its import. */
function readAll(): Map<string, Kept> {
  const text = readStored(NAME);
  let all: unknown = null;
  try {
    all = text === null ? null : JSON.parse(text);
  } catch {
    // Not what this wrote: nothing is kept.
  }
  const kept = new Map<string, Kept>();
  if (typeof all !== "object" || all === null) return kept;
  for (const [id, entry] of Object.entries(all)) {
    const one = keptOf(entry);
    if (one !== null) kept.set(id, one);
  }
  return kept;
}

function writeAll(all: ReadonlyMap<string, Kept>): void {
  const entries = [...all].map(([id, { until, choices }]) => {
    const { unticked, unlinked, parent, folder } = choices;
    const place =
      parent === null
        ? null
        : { in: parent.in, id: parent.in === "space" ? parent.space_id : parent.page_id };
    return [id, { until, unticked, unlinked, parent: place, folder }] as const;
  });
  writeStored(NAME, entries.length === 0 ? null : JSON.stringify(Object.fromEntries(entries)));
}

/** What was chosen for this import, or what is chosen before anybody has. */
export function readChoices(of: ImportId): Choices {
  return readAll().get(of)?.choices ?? noChoices;
}

/** Keeps what was chosen for an import, until the server drops the upload at `until`. */
export function writeChoices(of: ImportId, choices: Choices, until: Timestamp): void {
  const all = readAll();
  all.set(of, { choices, until: Date.parse(until) });
  writeAll(all);
}

/**
 * Nothing is left to choose for these imports: they are over, or were discarded, or the server
 * does not have them. Those of every other import stay, whatever workspace they are in. What the
 * server has dropped by now goes with them.
 */
export function forgetChoices(of: readonly string[], now = Date.now()): void {
  const all = readAll();
  const gone = [...all].filter(([id, { until }]) => of.some((one) => one === id) || until < now);
  if (gone.length === 0) return;
  for (const [id] of gone) all.delete(id);
  writeAll(all);
}

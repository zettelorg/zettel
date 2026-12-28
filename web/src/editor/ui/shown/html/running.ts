import { readStored, storedNames, writeStored } from "@/lib/storage";

import { createRandomId } from "../../../schema/ids";
import { isSame, lose, readSource, type Source, type Yes } from "./agreed";

/**
 * Which scripts run, noted before they start. A script that never ends stops the whole page in a
 * browser that gives a frame no process of its own, and it would do so again whenever the page is
 * opened: nobody could repair it. So a note that somebody finds, and that no page answers for, is
 * of scripts that were running when their page stopped or died. Their yes is gone then, and whoever
 * opens the page is asked again and told why.
 *
 * A note is there for as long as its scripts run, also while nobody looks at the tab, since they can
 * stop the page at any time. It goes when they end and when the page is left, which only a page
 * that still lives can do.
 */
const NOTE = "html-running:";

/** This page, from when it is loaded to when it is left. */
const self = createRandomId();

/** How long another page has to say that it is alive. */
export const PATIENCE = 1000;

/** What a note says: which page runs the scripts of which source, by which yes. */
interface Note extends Source {
  tab: string;
  yes: string;
}

/** The notes of this page, by the names that they are kept under, which mean nothing. */
const own = new Map<string, Note>();

function readNote(stored: string | null): Note | null {
  try {
    const note: unknown = JSON.parse(stored ?? "null");
    if (typeof note !== "object" || note === null) return null;
    const source = readSource(note);
    if (source === null || !("tab" in note) || !("yes" in note)) return null;
    const { tab, yes } = note;
    return typeof tab === "string" && typeof yes === "string" ? { ...source, tab, yes } : null;
  } catch {
    return null;
  }
}

/** The notes that other pages have left, each with the name that it is kept under. */
const others = (): [string, Note | null][] =>
  storedNames(NOTE)
    .filter((name) => !own.has(name))
    .map((name) => [name, readNote(readStored(name))]);

function write(isThere: boolean): void {
  for (const [name, note] of own) writeStored(name, isThere ? JSON.stringify(note) : null);
}

type Said = { asks: string } | { alive: string };

function read(data: unknown): Said | null {
  if (typeof data !== "object" || data === null) return null;
  if ("asks" in data && typeof data.asks === "string") return { asks: data.asks };
  return "alive" in data && typeof data.alive === "string" ? { alive: data.alive } : null;
}

let channel: BroadcastChannel | null = null;
const alive = new Set<string>();
const listeners = new Set<() => void>();

/** The line between the pages of this browser. A page that has stopped says nothing on it. */
function line(): BroadcastChannel {
  if (channel) return channel;
  channel = new BroadcastChannel("zettel:html-running");
  channel.onmessage = ({ data }: MessageEvent<unknown>) => {
    const said = read(data);
    if (said && "asks" in said && said.asks !== self) channel?.postMessage({ alive: self });
    if (!said || !("alive" in said)) return;
    alive.add(said.alive);
    for (const listener of [...listeners]) listener();
  };
  // A page that is left, or that the browser puts to sleep, runs nothing, and says so while it can.
  for (const [leaves, comes] of [
    ["pagehide", "pageshow"],
    ["freeze", "resume"],
  ] as const) {
    window.addEventListener(leaves, () => write(false));
    window.addEventListener(comes, () => write(true));
  }
  return channel;
}

type Found = (note: Note) => boolean;

/**
 * Looks for what the scripts of a block did to pages that are gone. A note of that block which no
 * living page answers for is taken away, and the yes that those scripts ran by is gone. Calls `then`
 * when that is known: at once where nobody has a note of the block, else when all who have one have
 * said that they are alive, or have had their time. Returns how to stop waiting.
 */
export function settle(source: Source | null, then: () => void): () => void {
  const isOfBlock: Found = (note) => note.page === source?.page && note.block === source.block;
  const left = others();
  // What nobody can read is of nobody.
  for (const [name, note] of left) if (note === null) writeStored(name, null);
  const found = left.flatMap(([name, note]) => (note && isOfBlock(note) ? [{ name, note }] : []));
  if (found.length === 0) {
    then();
    return () => undefined;
  }
  alive.clear();
  const end = () => {
    stop();
    for (const { name, note } of found) {
      if (alive.has(note.tab)) continue;
      writeStored(name, null);
      lose(note, { yes: note.yes }, "endless");
    }
    then();
  };
  const look = () => {
    if (found.every(({ note }) => alive.has(note.tab))) end();
  };
  const timer = setTimeout(end, PATIENCE);
  const stop = () => {
    clearTimeout(timer);
    listeners.delete(look);
  };
  listeners.add(look);
  line().postMessage({ asks: self });
  return stop;
}

/** The scripts of a source start now, by this yes. Returns what to call when they have ended. */
export function begins(source: Source | null, by: Yes): () => void {
  if (source === null) return () => undefined;
  line();
  const name = `${NOTE}${createRandomId()}`;
  const note = { ...source, tab: self, yes: by.yes };
  own.set(name, note);
  writeStored(name, JSON.stringify(note));
  return () => {
    own.delete(name);
    writeStored(name, null);
  };
}

/** For tests: whether there is a note that this page runs the scripts of a source. */
export const isNoted = (source: Source): boolean =>
  [...own].some(([name, note]) => isSame(note, source) && readStored(name) !== null);

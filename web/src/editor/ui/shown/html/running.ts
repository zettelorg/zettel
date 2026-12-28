import { readStored, storedNames, writeStored } from "@/lib/storage";

import { createRandomId } from "../../../schema/ids";

/**
 * Which HTML blocks run, noted before they start. A script that never ends stops the whole page in a
 * browser that gives a frame no process of its own, and it would do so again whenever the page is
 * opened: nobody could repair it. So a note that somebody finds, and that no tab answers for, is of a
 * block that stopped a page. It does not start by itself then, in whatever tab.
 *
 * The note stays for as long as the block runs, since it can stop the page at any time, and goes when
 * it ends, when the page is left, and when a page that was hidden is still alive a moment later.
 */
const NOTE = "html-running:";

/** This page, from when it is loaded to when it is left. */
const self = createRandomId();

/** How long another tab has to say that it is alive. */
export const PATIENCE = 1000;

const running = new Set<string>();

const noteOf = (tab: string, block: string): string => `${NOTE}${tab}:${block}`;

function note(isThere: boolean): void {
  for (const block of running) writeStored(noteOf(self, block), isThere ? "runs" : null);
}

/** The other pages that have a note of the block. */
const othersWith = (block: string): string[] =>
  storedNames(NOTE)
    .filter((name) => name.endsWith(`:${block}`))
    .map((name) => name.slice(NOTE.length, -block.length - 1))
    .filter((tab) => tab !== self);

type Said = { asks: string } | { alive: string };

function read(data: unknown): Said | null {
  if (typeof data !== "object" || data === null) return null;
  if ("asks" in data && typeof data.asks === "string") return { asks: data.asks };
  return "alive" in data && typeof data.alive === "string" ? { alive: data.alive } : null;
}

let channel: BroadcastChannel | null = null;
const alive = new Set<string>();
const listeners = new Set<() => void>();

/** The line between the tabs of this browser. A page that has stopped says nothing on it. */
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
  let hidden: ReturnType<typeof setTimeout> | undefined;
  document.addEventListener("visibilitychange", () => {
    clearTimeout(hidden);
    if (document.visibilityState === "hidden") hidden = setTimeout(() => note(false), PATIENCE);
    else note(true);
  });
  window.addEventListener("pagehide", () => note(false));
  window.addEventListener("pageshow", () => note(true));
  return channel;
}

/**
 * Whether a block may start by itself: at once where nobody has a note of it, else when all who have
 * one have said that they are alive. Returns how to stop waiting.
 */
export function mayStart(block: string | null, tell: (may: boolean) => void): () => void {
  const others = block === null ? [] : othersWith(block);
  if (others.length === 0) {
    tell(true);
    return () => undefined;
  }
  alive.clear();
  const end = (may: boolean) => {
    stop();
    tell(may);
  };
  const look = () => {
    if (others.every((tab) => alive.has(tab))) end(true);
  };
  const timer = setTimeout(() => end(false), PATIENCE);
  const stop = () => {
    clearTimeout(timer);
    listeners.delete(look);
  };
  listeners.add(look);
  line().postMessage({ asks: self });
  return stop;
}

/** Somebody wants the block to start, whatever it did before. */
export function forgive(block: string | null): void {
  if (block === null) return;
  for (const tab of othersWith(block)) writeStored(noteOf(tab, block), null);
}

export function begins(block: string | null): void {
  if (block === null) return;
  line();
  running.add(block);
  writeStored(noteOf(self, block), "runs");
}

export function ends(block: string | null): void {
  if (block === null) return;
  running.delete(block);
  writeStored(noteOf(self, block), null);
}

/** For tests: whether there is a note that this page has the block running. */
export const isNoted = (block: string): boolean => readStored(noteOf(self, block)) !== null;

import { Editor } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";
import { afterEach, describe, expect, it, vi } from "vitest";

import { sessionOver } from "@/lib/session-end";

import { pageBodyOptions } from "../collab/body";
import { deleteBlocks, moveDown, moveUp } from "../flat/moving";
import { indent, outdent } from "../flat/nesting";
import { select } from "../fuzz/client";
import { board } from "./board";
import { isKept } from "./given-up";
import type { Pool } from "./pool";
import type { FakeSite } from "./testing/fake-site";
import { ben } from "./testing/fake-server";
import { openPool, page, W } from "./testing/pool";
import { openView, type PageView } from "./testing/view";

/**
 * Many ways through what can happen to an open page, taken at random, and through what somebody
 * can do to its lines: type, move them up, down, in and out, split, join and delete them, while
 * somebody else types in the same lines. After
 * every step, each word that was typed and not deleted is stored, or in a document that still
 * sends, or in an offer that is open, and the browser asks before the tab goes. A seed names a walk, so one that fails can be taken again.
 */

const P = page(1);
const WALKS = 300;
const STEPS = 16;

/** Numbers that look random and are the same for the same seed. */
function random(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

interface World {
  site: FakeSite;
  pool: Pool;
  /** Every word that was typed, and that the person has not deleted. */
  words: string[];
  /** How many words were typed. */
  typed: number;
  /** A number below `below`, at random. */
  pick: (below: number) => number;
  /** Somebody else who has the page open, and what they have typed. */
  other: PageView;
  theirs: number;
}

/**
 * Does something in the text of the page as it is on screen, if that takes typing: with an editor
 * on its document, as a page view has one.
 */
function edit(world: World, act: (editor: Editor) => void): void {
  const { typing, body } = sessionOf(world).view;
  if (typing === "closed" || body === null) return;
  const editor = new Editor({
    ...pageBodyOptions,
    element: document.createElement("div"),
    extensions: body.extensions,
  });
  act(editor);
  editor.destroy();
}

/** Puts the caret into a line, chosen at random, as far in as `offset` says of its text. */
function caretIn(world: World, editor: Editor, offset: (text: string) => number): number {
  const line = world.pick(editor.state.doc.childCount);
  select({ editor }, line, offset(editor.state.doc.child(line).textContent));
  return line;
}

const run = (editor: Editor, command: Command): boolean =>
  command(editor.state, (tr) => editor.view.dispatch(tr));

/** A change to the lines themselves, with the caret somewhere in one of them. */
const changes = (command: Command) => (world: World) => {
  edit(world, (editor) => {
    caretIn(world, editor, () => 0);
    run(editor, command);
  });
};

const sessionOf = ({ pool }: World) => {
  const session = pool.get(P);
  if (session === null) throw new Error("The page was closed");
  return session;
};

/** What can happen, each by a name that a failing walk is told by. */
const STEPS_BY_NAME: Record<string, (world: World) => void | Promise<void>> = {
  type: (world) => {
    edit(world, (editor) => {
      // Three of a letter that no other word has: however the editor tells the change, they stay together.
      const word = String.fromCharCode(65 + world.typed).repeat(3);
      world.typed += 1;
      world.words.push(word);
      caretIn(world, editor, (text) => text.length);
      editor.view.dispatch(editor.state.tr.insertText(word));
    });
  },
  // Two people in one line: his words reach her through the server, and stand among hers.
  "somebody else types in one of the lines": (world) => {
    const { other } = world;
    if (!other.hasText || other.session.view.typing !== "open") return;
    const lines = other.lines();
    const line = world.pick(lines.length);
    // At one end of the line, or in front of one of its words: never through a word.
    const starts = [...(lines[line] ?? "").matchAll(/(?<=\s)\S/g)].map(({ index }) => index);
    const places = [0, (lines[line] ?? "").length, ...starts];
    world.theirs += 1;
    other.type(line, places[world.pick(places.length)] ?? 0, `b${world.theirs} `);
  },
  "a line is moved up": changes(moveUp),
  "a line is moved down": changes(moveDown),
  "a line is moved in": changes(indent),
  "a line is moved out": changes(outdent),
  "a line is split in front of a word": (world) => {
    edit(world, (editor) => {
      // Never through a word: it is looked for as a whole afterwards.
      const first = (text: string) => Math.max(text.search(/[A-Z]{3}/), 0);
      caretIn(world, editor, first);
      editor.commands.keyboardShortcut("Enter");
    });
  },
  "a line is joined to the one above": (world) => {
    edit(world, (editor) => {
      caretIn(world, editor, () => 0);
      editor.commands.keyboardShortcut("Backspace");
    });
  },
  "a line is deleted": (world) => {
    edit(world, (editor) => {
      caretIn(world, editor, () => 0);
      const before = editor.state.doc.textContent;
      run(editor, deleteBlocks);
      // Whoever deletes a line, with the lines under it, does not want their words any more.
      const after = editor.state.doc.textContent;
      const isGone = (word: string) => before.includes(word) && !after.includes(word);
      world.words = world.words.filter((word) => !isGone(word));
    });
  },
  "the connection breaks": ({ site }) => site.server(P).closeAll(1006),
  "the server restarts": ({ site }) => site.server(P).closeAll(1012),
  "the page starts over": ({ site }) => site.server(P).startOver(),
  "the client id is taken": ({ site }) => site.server(P).closeAll(4409),
  "the session ends": ({ site }) => site.server(P).closeAll(4401),
  "the app hears that the session is over": () => sessionOver.set(true),
  "the same person signs in again": ({ pool }) => {
    sessionOver.set(false);
    pool.resume();
  },
  "the page stops": ({ site }) => site.server(P).closeAll(4400),
  "the page is gone": ({ site }) => site.server(P).closeAll(4404),
  "the page is too large for this server": ({ site }) => site.server(P).closeAll(4507),
  "there is no room": ({ site }) => site.server(P).closeAll(4429),
  "the network is back": (world) => sessionOf(world).wake(),
  "the server stops answering": ({ site }) => {
    site.server(P).isAnswering = false;
  },
  "the server answers": ({ site }) => site.server(P).answer(),
  "the server stores no more": ({ site }) => {
    site.server(P).autosave = false;
  },
  "the server stores again": ({ site }) => {
    site.server(P).autosave = true;
    site.server(P).save();
  },
  "a moment passes": async () => {
    await vi.advanceTimersByTimeAsync(300);
  },
  "a second passes": async () => {
    await vi.advanceTimersByTimeAsync(1100);
  },
  "somebody is about to be asked to sign in": ({ pool }) => {
    void pool.beforeSignIn();
  },
  "the person puts an offer away whose words are still in their document": (world) => {
    // Not of a page that has stopped: that says that the words are dealt with.
    if (sessionOf(world).view.phase.is === "stopped") return;
    for (const offer of board.offers()) if (!isKept(offer)) board.closeOffer(offer.id);
  },
};

const NAMES = Object.keys(STEPS_BY_NAME);

/** The words that are neither stored, nor in a document that still sends, nor on offer. */
function lost(world: World): string[] {
  const session = sessionOf(world);
  const stored = world.site.server(P).text().join("\n");
  const offered = board
    .offers()
    .map(({ text }) => text)
    .join("\n");
  const sends = session.view.phase.is !== "stopped";
  const held = [session.late.unsent?.text ?? "", sends ? (session.unsent?.text ?? "") : ""].join(
    "\n",
  );
  return world.words.filter(
    (word) => !stored.includes(word) && !offered.includes(word) && !held.includes(word),
  );
}

/** The words of which an offer shows some letters and not all: no word is ever shown with a hole. */
function broken({ words }: World): string[] {
  const texts = board.offers().map(({ text }) => text);
  const letters = (text: string, word: string) => text.split(word.charAt(0)).length - 1;
  return words.filter((word) => texts.some((text) => letters(text, word) % word.length !== 0));
}

/** Whether the browser asks before the tab goes. */
function asks(): boolean {
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return leaving.defaultPrevented;
}

/** The steps that only somebody at the keyboard takes: typing, and changes to the lines. */
const AT_THE_KEYBOARD = NAMES.filter((name) => name === "type" || name.startsWith("a line "));

/**
 * One walk. It begins with `first`, and takes its other steps at random from `among`. Says what
 * went wrong, with the way there, or `null`.
 */
async function walk(seed: number, first: readonly string[], among: readonly string[]) {
  const next = random(seed);
  const { site, pool } = openPool();
  const pick = (below: number) => Math.floor(next() * below);
  const other = openView(site.server(P), { who: ben });
  const world: World = { site, pool, words: [], typed: 0, pick, other, theirs: 0 };
  pool.hold(W, P);
  await site.quiet(false);
  const taken: string[] = [];
  for (let step = 0; step < STEPS; step += 1) {
    const name = first[step] ?? among[pick(among.length)] ?? "type";
    taken.push(name);
    await STEPS_BY_NAME[name]?.(world);
    await site.quiet(false);
    const missing = lost(world);
    const stored = site.server(P).text().join("\n");
    const unstored = world.words.filter((word) => !stored.includes(word));
    const told = `seed ${seed}: ${taken.join(", ")}`;
    if (missing.length > 0) return `${told}: lost ${missing.join(",")}`;
    const torn = broken(world);
    if (torn.length > 0) return `${told}: an offer has a part of ${torn.join(",")}`;
    if (unstored.length > 0 && !asks()) return `${told}: nobody asks about ${unstored.join(",")}`;
  }
  other.close();
  pool.destroy();
  board.erase();
  sessionOver.set(false);
  return null;
}

afterEach(() => {
  sessionOver.set(false);
  vi.useRealTimers();
});

async function walks(
  count: number,
  first: readonly string[],
  among: readonly string[],
): Promise<string[]> {
  vi.useFakeTimers();
  const failed: string[] = [];
  for (let seed = 1; seed <= count; seed += 1) {
    const fault = await walk(seed, first, among);
    if (fault !== null) failed.push(fault);
    sessionOver.set(false);
  }
  return failed;
}

describe("whatever happens to a page, in whatever order", () => {
  it("no word that was typed is lost without a question", async () => {
    expect(await walks(WALKS, [], NAMES)).toEqual([]);
  });

  // The rare moment, taken often: words that the server has not stored, a document that is given
  // up, and somebody who goes on at the keyboard in the second after it.
  it.each(["the page starts over", "the client id is taken"])(
    "nor when %s over unsent words, and somebody types on and changes lines in that second",
    async (end) => {
      const first = ["the server stores no more", "type", "type", end];
      const then = [
        ...AT_THE_KEYBOARD,
        ...AT_THE_KEYBOARD,
        "a second passes",
        "the server answers",
        "somebody else types in one of the lines",
      ];
      expect(await walks(WALKS / 2, first, then)).toEqual([]);
    },
  );
});

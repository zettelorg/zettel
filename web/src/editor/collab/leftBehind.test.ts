import type { Command } from "@tiptap/pm/state";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import { moveDown } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, onLocalUpdate, select, stopCapturing, type } from "../fuzz/client";
import {
  closeClients,
  closeClientsAfterEach,
  openClient,
  outline,
  Pair,
  runAt,
} from "../fuzz/pair";
import { block, seedPage } from "../fuzz/seed";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";

closeClientsAfterEach();

/** Every letter is in it once. */
const LETTERS = "abcdefghijklmnopqrstuvwxyz0123";

const link =
  (offset: number) =>
  ({ editor }: Client) => {
    select({ editor }, 0, offset);
    editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
  };

const at =
  (line: number, offset: number, command: Command) =>
  (client: Client): void =>
    runAt(client, line, offset, command);

describe("what is typed anywhere in a line stays between the same letters while somebody else", () => {
  it.each<[string, (client: Client) => void, number]>([
    ["presses Enter in the middle of it", at(0, 15, splitBlock), 0],
    ["presses Backspace in front of it", at(1, 0, joinBackward), 1],
    ["puts a page link into it", link(15), 0],
    ["moves it", at(0, 3, moveDown), 0],
    ["turns it into code", at(0, 3, turnInto({ kind: "code" })), 0],
    [
      "presses Enter in it twice",
      (client) => {
        runAt(client, 0, 20, splitBlock);
        runAt(client, 0, 10, splitBlock);
      },
      0,
    ],
  ])("%s", (_name, change, line) => {
    const wrong: string[] = [];
    for (const asOne of [false, true]) {
      for (let offset = 0; offset <= LETTERS.length; offset++) {
        const other = block("other", "OTHER");
        const own = block("own", LETTERS);
        const pair = new Pair(line === 0 ? [own, other] : [other, own]);
        change(pair.a);
        type(pair.b, line, offset, "#");
        pair.sync({ asOne });
        const page = pair.merged();
        const place = page.indexOf("#");
        const isBehind = offset > 0 && page[place - 1] === LETTERS[offset - 1];
        const isInFront = offset < LETTERS.length && page[place + 1] === LETTERS[offset];
        if (!isBehind && !isInFront) wrong.push(`${offset}: ${page}`);
        closeClients();
      }
    }
    expect(wrong).toEqual([]);
  });
});

const lines = [block("a", "First one. Second one here."), block("b", "End")];

it("each of several corrections goes to its own place", () => {
  const pair = new Pair(lines);
  runAt(pair.a, 0, 10, splitBlock);
  type(pair.b, 0, 11, "[1]");
  type(pair.b, 0, 20, "[2]");
  type(pair.b, 0, 33, "[3]");
  expect(pair.merged()).toBe("First one. |  [1]Second[2] one here.[3] | End");
});

it("whoever goes on typing after that does so in the same sentence", () => {
  const pair = new Pair(lines);
  runAt(pair.a, 0, 10, splitBlock);
  type(pair.b, 0, 27, " And");
  pair.sync();
  const { view } = pair.b.editor;
  view.dispatch(view.state.tr.insertText(" more."));
  expect(pair.merged()).toBe("First one. |  Second one here. And more. | End");
});

/** It writes the second sentence into a line of its own, without the space in front of it. */
function splitAsProgram(client: Client, sentence: string): void {
  const body = bodyOf(client.doc);
  const [line] = blocksOf(body);
  const text = line?.get(0);
  if (!(text instanceof Y.XmlText)) throw new Error("The line has a text");
  client.doc.transact(() => {
    const own = new Y.XmlElement("textBlock");
    own.insert(0, [new Y.XmlText(sentence)]);
    own.setAttribute("id", "new");
    body.insert(1, [own]);
    text.delete(10, text.length - 10);
  });
}

it("a sentence is known again when a program has written it without its space", () => {
  const pair = new Pair(lines);
  splitAsProgram(pair.a, "Second one here.");
  type(pair.b, 0, 27, " TYPED");
  expect(pair.merged()).toBe("First one. | Second one here. TYPED | End");
});

it("a program that only deletes a sentence leaves what was typed there", () => {
  const pair = new Pair(lines);
  splitAsProgram(pair.a, "Nothing like it.");
  type(pair.b, 0, 17, "TYPED");
  expect(pair.merged()).toBe("First one.TYPED | Nothing like it. | End");
});

it("a line that others wrote in earlier is not where a text has gone", () => {
  const pair = new Pair([
    block("a", "First: "),
    block("b", "It is deprecated since May."),
    block("c", "End"),
  ]);
  type(pair.a, 0, 7, "deprecated");
  pair.sync();
  select(pair.a, 1, 6, 16);
  pair.a.editor.view.dispatch(pair.a.editor.state.tr.deleteSelection());
  type(pair.b, 1, 11, "[X]");
  expect(pair.merged()).toBe("First: deprecated | It is [X] since May. | End");
});

it("a text that two people have left behind while the page waited is there once", () => {
  const page = seedPage([block("a", "First. Second."), block("b", "End")]);
  const [bob, ana, carl, dora] = [200, 100, 300, 400].map((clientId, index) =>
    openClient(page, { index, clientId }),
  );
  if (!bob || !ana || !carl || !dora) throw new Error("Four people were expected");
  const changesOf = (client: Client, change: () => void): Uint8Array[] => {
    const all: Uint8Array[] = [];
    onLocalUpdate(client, (bytes) => all.push(bytes));
    change();
    return all;
  };
  type(bob, 0, 10, "X");
  const splits = [
    changesOf(ana, () => runAt(ana, 0, 6, splitBlock)),
    changesOf(carl, () => runAt(carl, 0, 2, splitBlock)),
  ];
  const [first, second] = changesOf(dora, () => {
    type(dora, 1, 3, "1");
    type(dora, 1, 4, "2");
  });
  if (!first || !second) throw new Error("Two changes were expected");
  // Bob's page waits for the first change of Dora, and hears of both splits meanwhile.
  bob.receive([second]);
  for (const split of splits) bob.receive(split);
  bob.receive([first]);
  expect(outline(bob).split("X")).toHaveLength(2);
});

describe("text stays that somebody has left there on purpose", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["performance"] });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  /** Bob's text has arrived everywhere. */
  function known(pair: Pair): void {
    pair.sync();
    for (const { guard } of [pair.a, pair.b]) guard.stored();
  }

  it("the first half of a line that its author has just written", () => {
    const pair = new Pair([block("a", ""), block("b", "End")]);
    type(pair.b, 0, 0, "First one. Second one.");
    known(pair);
    runAt(pair.a, 0, 10, splitBlock);
    expect(pair.merged()).toBe("First one. |  Second one. | End");
  });

  it("the end of a line out of which a part was dragged, as soon as it has arrived", () => {
    const pair = new Pair([block("a", "one two "), block("b", "End")]);
    type(pair.b, 0, 8, "three");
    known(pair);
    vi.advanceTimersByTime(4000);
    // Something later is stored, too.
    type(pair.b, 1, 3, "!");
    known(pair);
    const { state, view } = pair.a.editor;
    const text = state.schema.text("two ");
    view.dispatch(state.tr.delete(5, 9).insert(state.tr.delete(5, 9).doc.content.size - 1, text));
    expect(pair.merged()).toBe("one three | End!two ");
  });
});

describe("an undo", () => {
  /** Ana does something, and Bob types behind "line" at the same time. */
  function together(command: Command, offset: number) {
    const pair = new Pair([
      block("a", "First line."),
      block("b", "Second line there."),
      block("c", "End"),
    ]);
    type(pair.b, 1, 11, "[X]");
    runAt(pair.a, 1, offset, command);
    stopCapturing(pair.a);
    pair.sync();
    return pair;
  }

  it("of a join leaves what others have typed in its sentence", () => {
    const pair = together(joinBackward, 0);
    expect(outline(pair.a)).toBe("First line.Second line[X] there. | End");
    pair.a.editor.commands.undo();
    expect(pair.merged()).toBe("First line. | Second line[X] there. | End");
  });

  it("takes away what followed its text, and a redo brings it back there", () => {
    const pair = together(splitBlock, 7);
    expect(outline(pair.a)).toBe("First line. | Second  | line[X] there. | End");
    pair.b.editor.commands.undo();
    expect(pair.merged()).toBe("First line. | Second  | line there. | End");
    pair.b.editor.commands.redo();
    expect(pair.merged()).toBe("First line. | Second  | line[X] there. | End");
  });
});

it("tells the server nothing about text that was never gone", () => {
  const pair = new Pair(lines);
  const told: number[] = [];
  pair.b.guard.onPutBack((putBack) => {
    told.push(...putBack.map(({ clocks }) => clocks.length));
  });
  runAt(pair.a, 0, 10, splitBlock);
  type(pair.b, 0, 20, "!");
  pair.sync();
  expect(told).toEqual([0]);
});

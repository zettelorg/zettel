import type { Command } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { deleteBlocks, moveDown, moveUp } from "../flat/moving";
import { indent } from "../flat/nesting";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { onLocalUpdate, run, select, type } from "../fuzz/client";
import { closeClientsAfterEach, openClient, outline, Pair, runAt } from "../fuzz/pair";
import { block, seedPage } from "../fuzz/seed";
import { threeLines as blocks, typistAndMover } from "../fuzz/typist";
import { bodyOf } from "./body";
import { type MergeGuard, mergeGuardOrigin } from "./mergeGuard";

closeClientsAfterEach();

const unguarded = { without: ["mergeGuard"] } as const;

/** What the two see in the end, first without the guard and then with it. */
const outcomes = (act: (options: { without?: readonly ["mergeGuard"] }) => string) => [
  act(unguarded),
  act({}),
];

describe("a block that goes away while somebody types in it", () => {
  /** The line typed into, then the outcome without and with the guard. */
  const cases: [string, Command, number, string, string][] = [
    // Moving "two" up is written as moving "one" down, so "one" is the block that is written again.
    ["move", moveUp, 0, "two | one | three", "two | one! | three"],
    ["join", joinBackward, 1, "onetwo | three", "onetwo! | three"],
    ["delete", deleteBlocks, 1, "one | three", "one | ! | three"],
    [
      "turn into code",
      turnInto({ kind: "code" }),
      1,
      "one | codeBlock:two | three",
      "one | codeBlock:two! | three",
    ],
  ];

  it.each(cases)("%s", (_name, command, line, bare, guarded) => {
    const outcome = outcomes((options) => {
      const pair = new Pair(blocks, options);
      runAt(pair.a, 1, 0, command);
      type(pair.b, line, 3, "!");
      return pair.merged();
    });
    expect(outcome).toEqual([bare, guarded]);
  });

  it("puts text back where it was typed, with its marks and its emoji in one piece", () => {
    const pair = new Pair(blocks);
    runAt(pair.a, 1, 0, moveUp);
    select(pair.b, 0, 1);
    pair.b.editor.chain().toggleMark("bold").insertContent("a👩‍💻b").run();
    expect(pair.merged()).toBe("two | oa👩‍💻bne | three");
    const { content } = pair.a.editor.getJSON();
    expect(content[1]?.content?.[1]).toEqual({
      type: "text",
      text: "a👩‍💻b",
      marks: [{ type: "bold" }],
    });
  });

  it("does not tear an emoji apart that the mover has typed since", () => {
    const pair = new Pair(blocks);
    runAt(pair.a, 1, 0, moveUp);
    type(pair.a, 1, 0, "👍👍 ");
    type(pair.b, 0, 1, "!");
    pair.sync({ asBatch: true });
    expect(pair.merged()).toBe("two | 👍👍 o!ne | three");
  });

  it("puts several pieces where their neighbours are, when a line was split and moved", () => {
    const pair = new Pair([block("x", "one two"), block("y", "")]);
    runAt(pair.a, 0, 3, splitBlock);
    runAt(pair.a, 0, 0, moveDown);
    type(pair.b, 0, 4, "1");
    type(pair.b, 0, 6, "2");
    expect(pair.merged()).toBe(" 1t2wo | one | ");
    const { doc } = pair.b;
    const moved = bodyOf(doc).get(1);
    expect(moved instanceof Y.XmlElement && moved.length).toBe(1);
  });

  it("puts line breaks and page links back too, as text where the block became code", () => {
    const linked = { type: "pageLink", attrs: { pageId: "p1" } };
    const pair = new Pair(blocks);
    runAt(pair.a, 1, 0, moveUp);
    runAt(pair.a, 2, 0, turnInto({ kind: "code" }));
    for (const [line, end] of [
      [0, 3],
      [2, 5],
    ] as const) {
      select(pair.b, line, end);
      pair.b.editor.commands.insertContent([{ type: "hardBreak" }, linked]);
    }
    expect(pair.merged()).toBe("two | one | codeBlock:three\nzettel:page/p1");
    const [, one] = pair.a.editor.getJSON().content;
    expect(one?.content?.map(({ type: name }): unknown => name)).toEqual([
      "text",
      "hardBreak",
      "pageLink",
    ]);
  });
});

describe("copies of one block", () => {
  it("two people moving it leave one", () => {
    const outcome = outcomes((options) => {
      const pair = new Pair(blocks, options);
      runAt(pair.a, 1, 0, moveUp);
      runAt(pair.b, 1, 0, moveUp);
      return pair.merged();
    });
    expect(outcome).toEqual(["two | one | one | three", "two | one | three"]);
  });

  it("two people turning it into code leave one", () => {
    const outcome = outcomes((options) => {
      const pair = new Pair([block("x", "text")], options);
      runAt(pair.a, 0, 0, turnInto({ kind: "code" }));
      runAt(pair.b, 0, 0, turnInto({ kind: "code" }));
      return pair.merged();
    });
    expect(outcome).toEqual(["codeBlock:text | codeBlock:text", "codeBlock:text"]);
  });

  it("both stay when each holds something the other lacks, under two ids", () => {
    const pair = new Pair(blocks);
    runAt(pair.a, 1, 0, moveUp);
    type(pair.a, 1, 3, "A");
    runAt(pair.b, 1, 0, moveUp);
    type(pair.b, 1, 3, "B");
    pair.sync({ asBatch: true });
    expect(pair.merged()).toMatch(/^two \| one[AB] \| one[AB] \| three$/);
    const ids = pair.a.editor.getJSON().content.map(({ attrs }) => String(attrs?.["id"]));
    expect(new Set(ids).size).toBe(4);
    expect(ids.filter((id) => id.startsWith("x"))).toHaveLength(2);
  });

  it("two people splitting at the same place leave the text after it twice", () => {
    const pair = new Pair([block("x", "one two")]);
    runAt(pair.a, 0, 4, splitBlock);
    runAt(pair.b, 0, 4, splitBlock);
    expect(pair.merged()).toBe("one  | two | two");
  });
});

describe("limits that are known", () => {
  it("a server that encodes updates again defeats the rescue", () => {
    const page = seedPage(blocks);
    const mover = openClient(page, { clientId: 100 });
    const typist = openClient(page, { clientId: 200 });
    type(typist, 0, 3, "!");
    runAt(mover, 1, 0, moveUp);
    // The server has the typing, applies the move, and sends its own encoding of the result.
    const server = new Y.Doc();
    Y.applyUpdate(server, Y.encodeStateAsUpdate(typist.doc));
    Y.applyUpdate(server, Y.encodeStateAsUpdate(mover.doc));
    typist.receive([Y.encodeStateAsUpdate(server, Y.encodeStateVector(typist.doc))]);
    expect(outline(typist)).toBe("two | one | three");
  });
});

describe("a batch", () => {
  it("has the effect of its updates one by one, in one transaction and one repair", () => {
    const outcome = [true, false].map((asBatch) => {
      const { typist, moves } = typistAndMover(moveUp, indent);
      let changes = 0;
      typist.doc.on("update", () => changes++);
      if (asBatch) typist.receive(moves);
      else for (const move of moves) typist.receive([move]);
      return { text: outline(typist), changes };
    });
    expect(outcome.map(({ text }) => text)).toEqual(Array(2).fill(outcome[0]?.text));
    expect(outcome[0]?.text).toContain("one!");
    expect(outcome[0]?.changes).toBe(2);
  });

  it("that fails leaves no listener behind, and what it applied before is still guarded", () => {
    const { typist, moves } = typistAndMover(moveUp);
    const listeners = () => typist.doc._observers.get("afterTransaction")?.size;
    const before = listeners();
    // Readable, so the guard gets past decoding it, but its content is of no known kind.
    expect(() => typist.receive([...moves, Uint8Array.of(1, 1, 200, 1, 0, 31)])).toThrow();
    expect(listeners()).toBe(before);
    typist.receive([Uint8Array.of(0, 0)]);
    expect(outline(typist)).toBe("one! | two | three");
  });
});

it("repairs do not come back as repairs", () => {
  const pair = new Pair(blocks);
  let repairs = 0;
  for (const { doc } of [pair.a, pair.b]) {
    doc.on("update", (_bytes: Uint8Array, origin: unknown) => {
      if (origin === mergeGuardOrigin) repairs++;
    });
  }
  runAt(pair.a, 1, 0, moveUp);
  type(pair.b, 0, 3, "!");
  pair.merged();
  pair.merged();
  expect(repairs).toBe(1);
});

describe("while a change waits for another one", () => {
  /** B got A's move, and a change of somebody whose earlier change has not arrived. */
  function waiting() {
    const { typist, moves, mine } = typistAndMover(moveUp);
    const other = openClient(seedPage(blocks), { index: 2, clientId: 300 });
    const others: Uint8Array[] = [];
    onLocalUpdate(other, (bytes) => others.push(bytes));
    type(other, 2, 5, "1");
    type(other, 2, 6, "2");
    const [first, second] = others;
    if (!first || !second) throw new Error("Two changes were expected");
    typist.receive([second]);
    typist.receive(moves);
    return { typist, moves, mine, first };
  }

  it("the guard holds what it rescued, and writes it when nothing is missing", () => {
    const { typist, first } = waiting();
    expect(typist.guard.isWaiting()).toBe(true);
    expect(outline(typist)).toBe("two | one | three");
    expect(typist.guard.held()).toEqual([
      {
        client: 200,
        erased: [],
        blockId: "x",
        indent: 0,
        context: { before: ["o", "n", "e"], after: [], offset: 3 },
        after: null,
        pieces: [{ clock: 0, piece: { type: "text", text: "!", marks: {} } }],
      },
    ]);
    typist.receive([first]);
    expect(typist.guard.isWaiting()).toBe(false);
    expect(outline(typist)).toBe("two | one! | three12");
    expect(typist.guard.held()).toEqual([]);
  });

  it("text that is held survives in another document, stored as JSON in between", () => {
    const { typist, moves, mine } = waiting();
    const stored = JSON.stringify(typist.guard.held());
    const fresh = openClient(seedPage(blocks), { index: 1, clientId: 201 });
    fresh.receive([...mine, ...moves]);
    expect(outline(fresh)).toBe("two | one | three");
    const held: ReturnType<MergeGuard["held"]> = [];
    held.push(...typist.guard.held());
    expect(JSON.parse(stored)).toEqual(held);
    fresh.guard.restore(held);
    expect(outline(fresh)).toBe("two | one! | three");
  });
});

it("leaves a page alone that nobody else changes", () => {
  const { typist } = typistAndMover();
  const before = Y.encodeStateVector(typist.doc);
  typist.receive([]);
  run(typist, () => true);
  expect(Y.encodeStateVector(typist.doc)).toEqual(before);
});

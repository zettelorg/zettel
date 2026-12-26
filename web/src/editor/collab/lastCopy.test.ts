import type { Command } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { deleteBlocks, moveBlock, moveDown, moveUp } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, linesOf, select, stopCapturing, type } from "../fuzz/client";
import { cut, redo, stored, twice, undo } from "../fuzz/doubles";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const code = turnInto({ kind: "code" });

/** The first line that has these words in it. */
function lineOf({ editor }: Client, words: string): number {
  let line = -1;
  let found = -1;
  editor.state.doc.descendants((node) => {
    if (!node.isTextblock) return true;
    line += 1;
    if (found < 0 && node.textContent.includes(words)) found = line;
    return false;
  });
  return found;
}

const on = (client: Client, words: string, command: Command) =>
  runAt(client, lineOf(client, words), 0, command);

function wipe(client: Client, line: number): void {
  select(client, line, 0, linesOf(client.editor.state.doc)[line]?.size ?? 0);
  client.editor.commands.deleteSelection();
}

/** The two people, once with the lower client id for Ana and once for Bob. */
const both = [
  ["Ana", (pair: Pair) => ({ ana: pair.a, bob: pair.b })],
  ["Bob", (pair: Pair) => ({ ana: pair.b, bob: pair.a })],
] as const;

const countOf = (pair: Pair, words: string): number => pair.merged().split(words).length - 1;

describe.each(both)(
  "a redo leaves a text that nobody wants gone, %s has the lower id",
  (_n, who) => {
    function open(...lines: string[]) {
      const pair = new Pair(lines.map((text, index) => block(`b${index}`, text)));
      /** Each of them in turn, and everybody sees and has stored what the one before has done. */
      const turns = (...steps: (() => unknown)[]) => {
        for (const step of steps) {
          step();
          stored(pair);
        }
      };
      return { pair, ...who(pair), turns };
    }

    it("when both had taken back what they did, at once", () => {
      const { pair, ana, bob, turns } = open("Milk", "Eggs", "End");
      turns(
        () => on(ana, "Eggs", code),
        () => on(bob, "Eggs", deleteBlocks),
        () => [undo(ana), undo(bob)],
        () => redo(ana),
      );
      expect(countOf(pair, "Eggs")).toBe(1);
    });

    it("when somebody else had brought it back before, in a block that stayed", () => {
      const { pair, ana, bob, turns } = open("Milk", "Eggs", "End");
      turns(
        () => on(ana, "Eggs", code),
        () => on(bob, "Eggs", moveDown),
        () => on(bob, "Eggs", moveUp),
        () => {
          stopCapturing(bob);
          wipe(bob, lineOf(bob, "Eggs"));
        },
        () => undo(bob),
        () => undo(ana),
        () => redo(ana),
      );
      expect(countOf(pair, "Eggs")).toBe(1);
    });

    it.each<[string, Command, Command | null]>([
      ["a move and a split", moveDown, null],
      ["a move and a join", moveDown, joinBackward],
    ])("when somebody has tidied up what was there twice, after %s", (_name, change, join) => {
      const { pair, ana, bob, turns } = open("Milk and eggs", "End", "Bread");
      turns(
        () => on(ana, "Milk", change),
        () => {
          if (join) on(bob, "eggs", join);
          else runAt(bob, lineOf(bob, "eggs"), 5, splitBlock);
        },
        () => undo(ana),
      );
      // Somebody takes away whatever is there twice, from below.
      turns(() => {
        while (outline(bob).split("eggs").length > 2) {
          const lines = outline(bob).split(" | ");
          wipe(
            bob,
            lines.findLastIndex((line) => line.includes("eggs")),
          );
        }
      });
      turns(() => redo(ana));
      expect(countOf(pair, "eggs")).toBeGreaterThan(0);
      turns(() => undo(ana));
      expect(countOf(pair, "eggs")).toBeGreaterThan(0);
    });
  },
);

describe("what somebody has deleted since", () => {
  const image = { type: "image", attrs: { fileId: "f1", alt: "A cat", indent: 0 } };
  const alts = ({ editor }: Client) =>
    editor.state.doc.children.flatMap(({ attrs }): unknown[] =>
      attrs["alt"] ? [attrs["alt"]] : [],
    );

  /** Ana moves the first of three lines or pictures, Bob does something, and then she undoes that. */
  function afterUndo(content: object[], act: (bob: Client) => void): Pair {
    const pair = new Pair([block("x", "End")]);
    pair.a.editor.commands.insertContentAt(0, content);
    stopCapturing(pair.a);
    pair.sync();
    runAt(pair.a, 0, 0, moveBlock(0, { before: content.length, indent: 0 }));
    stopCapturing(pair.a);
    pair.sync();
    act(pair.b);
    pair.sync();
    undo(pair.a);
    return pair;
  }

  const removeAt = (at: number) => (bob: Client) => {
    const { doc, tr } = bob.editor.state;
    const pos = doc.children.slice(0, at).reduce((sum, { nodeSize }) => sum + nodeSize, 0);
    bob.editor.view.dispatch(tr.delete(pos, pos + doc.child(at).nodeSize));
  };

  it("a picture stays away when the move of it is undone", () => {
    const line = { type: "textBlock", content: [{ type: "text", text: "Milk" }] };
    const pair = afterUndo([image, line], removeAt(1));
    expect(alts(pair.a)).toEqual([]);
    expect(pair.merged()).toBe("Milk | End");
  });

  it("a table stays away, with all that was in it", () => {
    const cell = (text: string) => ({ type: "tableCell", content: [{ type: "text", text }] });
    const table = {
      type: "table",
      content: [{ type: "tableRow", content: [cell("a"), cell("b")] }],
    };
    const line = { type: "textBlock", content: [{ type: "text", text: "Milk" }] };
    const pair = afterUndo([table, line], removeAt(1));
    expect(pair.merged()).toBe("Milk | End");
    expect(pair.a.editor.state.doc.childCount).toBe(2);
  });

  it("a word stays away although Yjs restores it into a line that has been written again since", () => {
    const pair = new Pair([block("x", "one two three"), block("y", "End")]);
    const steps = [
      () => runAt(pair.a, 0, 4, splitBlock),
      () => runAt(pair.a, 0, 0, deleteBlocks),
      () => undo(pair.a),
      () => runAt(pair.b, 0, 0, code),
      () => cut(pair.b, 1, 0, 4),
      () => undo(pair.a),
    ];
    for (const step of steps) {
      step();
      stopCapturing(pair.a);
      stored(pair);
    }
    expect(pair.merged()).toBe("codeBlock:one  | three | End");
  });

  it("a word stays away that was put back in the middle of a line, and the rest comes", () => {
    const pair = new Pair([block("x", "one two three")]);
    runAt(pair.a, 0, 0, code);
    stopCapturing(pair.a);
    pair.sync();
    select(pair.b, 0, 4, 8);
    pair.b.editor.commands.deleteSelection();
    pair.sync();
    undo(pair.a);
    expect(pair.merged()).toBe("one three");
    redo(pair.a);
    expect(pair.merged()).toBe("codeBlock:one three");
  });
});

describe("whoever had deleted one of two copies", () => {
  it("leaves the last one when they do it again and somebody else deletes the other one", () => {
    const pair = twice();
    cut(pair.a, 1, 0, 8);
    stored(pair);
    undo(pair.a);
    stored(pair);
    cut(pair.b, 0, 4, 12);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milk | and eggs");
    redo(pair.a);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milk | and eggs");
  });

  it("leaves the last one also when somebody else had deleted the other one before, and undone it", () => {
    const pair = twice();
    cut(pair.b, 0, 4, 12);
    stored(pair);
    undo(pair.b);
    stored(pair);
    cut(pair.a, 1, 0, 8);
    stored(pair);
    undo(pair.a);
    stored(pair);
    cut(pair.b, 0, 4, 12);
    stored(pair);
    redo(pair.a);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milk | and eggs");
  });

  it("leaves the last one when a page link had been put back in the middle of theirs", () => {
    const pair = twice("Bread", "End");
    runAt(pair.b, 1, 0, moveBlock(1, { before: 4, indent: 0 }));
    select(pair.a, 1, 4);
    pair.a.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
    stored(pair);
    // What was behind the link is there twice now, and the link counts as one. The second one had to be
    // written again for it.
    expect(pair.merged()).toBe("codeBlock:Milkand eggs | Bread | End | and eggseggs");
    type(pair.a, 3, 9, "!");
    cut(pair.a, 3, 10, 14);
    stored(pair);
    undo(pair.a);
    stored(pair);
    cut(pair.b, 0, 8, 12);
    cut(pair.b, 3, 5, 9);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milkand  | Bread | End | and !eggs");
    redo(pair.a);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milkand  | Bread | End | and !eggs");
  });

  it("gets theirs back when the other one is deleted too", () => {
    const pair = twice();
    cut(pair.a, 1, 0, 8);
    stored(pair);
    cut(pair.b, 0, 4, 12);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milk | ");
    undo(pair.a);
    stored(pair);
    expect(pair.merged()).toBe("codeBlock:Milk | and eggs");
  });
});

it("a word that was put back behind a page link is known when the link is undone", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")]);
  runAt(pair.a, 1, 0, moveUp);
  type(pair.a, 1, 3, " more words");
  select(pair.b, 0, 3);
  pair.b.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
  stopCapturing(pair.b);
  pair.sync({ asBatch: true });
  for (const step of [undo, redo, undo]) {
    step(pair.b);
    expect(pair.merged()).toBe("two | one more words");
  }
});

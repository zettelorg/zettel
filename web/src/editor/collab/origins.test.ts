import type { Command } from "@tiptap/pm/state";
import { expect, it } from "vitest";

import { duplicateBlocks, moveDown } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, select } from "../fuzz/client";
import { closeClientsAfterEach, openBlocks } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { leavesOf, Origins } from "./origins";

closeClientsAfterEach();

/** What was written, with where each letter was before: which letter of the page, or nothing. */
function lettersAfter(client: Client, line: number, offset: number, command: Command): string[] {
  select(client, line, offset);
  const { doc } = client.editor.state;
  const before = leavesOf(doc, -1).flatMap(({ node, pos }) =>
    Array.from({ length: node.nodeSize }, (_, at) => pos + at),
  );
  const changes: Parameters<typeof client.editor.view.dispatch>[0][] = [];
  command(client.editor.state, (tr) => changes.push(tr), client.editor.view);
  const origins = new Origins(changes);
  const page = changes.at(-1)?.doc ?? doc;
  return leavesOf(page, -1).map(({ node, pos }) =>
    Array.from({ length: node.nodeSize }, (_, at) => {
      const [origin] = origins.of(pos + at, 1);
      return origin ? String(before.indexOf(origin.from)) : "-";
    }).join(" "),
  );
}

const lines = () => openBlocks([block("x", "ab"), block("y", "ab"), block("z", "ab")]);

it.each([
  ["a split", 0, 1, splitBlock, ["0", "1", "2 3", "4 5"]],
  ["a join", 1, 0, joinBackward, ["0 1 2 3", "4 5"]],
  ["a move", 0, 0, moveDown, ["2 3", "0 1", "4 5"]],
  ["code", 1, 0, turnInto({ kind: "code" }), ["0 1", "2 3", "4 5"]],
])("knows where each letter was before %s, though all lines say the same", (...given) => {
  const [, line, offset, command, expected] = given;
  expect(lettersAfter(lines(), line, offset, command)).toEqual(expected);
});

it("knows the letters of a second copy as new", () => {
  expect(lettersAfter(lines(), 1, 0, duplicateBlocks)).toEqual(["0 1", "2 3", "- -", "4 5"]);
});

it("takes the address of a page link in code for the link", () => {
  const client = openBlocks([block("x", "ab")]);
  select(client, 0, 1);
  client.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p" } });
  const [letters = ""] = lettersAfter(client, 0, 0, turnInto({ kind: "code" }));
  expect(letters.split(" ")).toEqual(["0", ...Array.from("zettel:page/p", () => "1"), "2"]);
});

it("knows a block as new that holds the same text as one that is back", () => {
  const client = lines();
  const twice: Command = (state, dispatch) => {
    const [first] = state.doc.children;
    if (!first) return false;
    const other = first.type.create({ id: "new" }, first.content);
    dispatch?.(state.tr.replaceWith(0, first.nodeSize, [first, other]));
    return true;
  };
  expect(lettersAfter(client, 0, 0, twice)).toEqual(["0 1", "- -", "2 3", "4 5"]);
});

it("follows what was written again to a block with another name", () => {
  const client = lines();
  const [first] = client.editor.state.doc.children;
  const copied: Command = (state, dispatch) => {
    const { doc, tr } = state;
    const named = doc.children
      .slice(1)
      .map((node) => node.type.create({ id: "new" }, node.content));
    dispatch?.(tr.replaceWith(first?.nodeSize ?? 0, doc.content.size, named));
    return true;
  };
  expect(lettersAfter(client, 0, 0, copied)).toEqual(["0 1", "2 3", "4 5"]);
});

import type { Command, EditorState } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { after, hasNoGaps, pageOf, selecting, shownPage } from "../fuzz/page";
import { Rng } from "../fuzz/rng";
import { idOf, readBlocks, subtreeEnd } from "./model";
import { deleteBlocks, duplicateBlocks, moveBlock, moveDown, moveUp } from "./moving";
import { indent, outdent } from "./nesting";
import { joinBackward, joinForward, splitBlock } from "./text";
import { turnInto } from "./turnInto";

const KINDS = ["", "todo:", "toggle:", "numbered:", "codeBlock:", "divider:"];

function randomPage(rng: Rng, { gaps }: { gaps: boolean }): EditorState {
  let above = -1;
  return pageOf(
    ...Array.from({ length: 2 + rng.int(8) }, (_, index) => {
      const level = rng.int(gaps ? 6 : above + 2);
      above = level;
      const kind = rng.pick(KINDS);
      const text =
        kind === "divider:" ? "" : String.fromCharCode(0x4e00 + index).repeat(rng.int(3));
      return `${">".repeat(level)}${kind}${text}`;
    }),
  );
}

/** A selection of a random stretch of the page that begins and ends in blocks with text. */
function randomSelection(rng: Rng, state: EditorState): EditorState {
  const texts = readBlocks(state.doc).filter(({ node }) => node.isTextblock);
  if (texts.length === 0) return state;
  const point = (): [number, number] => {
    const { index, node } = rng.pick(texts);
    return [index, rng.pick([0, node.content.size, rng.int(node.content.size + 1)])];
  };
  const [from, to] = [point(), point()].toSorted(([a, x], [b, y]) => a - b || x - y);
  return from && to ? selecting(state, from, rng.chance(0.4) ? to : from) : state;
}

const letters = (state: EditorState) => state.doc.textContent.split("").toSorted().join("");

const arranging = { moveUp, moveDown, indent, outdent };
const writing = {
  splitBlock,
  joinBackward,
  joinForward,
  todo: turnInto({ kind: "todo" }),
  code: turnInto({ kind: "code" }),
};

function randomCommand(rng: Rng, state: EditorState): [string, Command] {
  const { childCount } = state.doc;
  const drop = moveBlock(rng.int(childCount), {
    before: rng.int(childCount + 1),
    indent: rng.int(4),
  });
  return rng.pick(
    Object.entries({ ...arranging, ...writing, deleteBlocks, duplicateBlocks, drop }),
  );
}

describe("random commands", () => {
  it("keep every block at most one level below the one above, and all text", () => {
    for (let seed = 1; seed <= 1500; seed++) {
      const rng = new Rng(seed);
      let state = randomPage(rng, { gaps: false });
      for (let step = 0; step < 6 && state.doc.childCount > 0; step++) {
        const before = randomSelection(rng, state);
        const [name, command] = randomCommand(rng, before);
        const label = `seed ${seed}, ${name} on ${shownPage(before).join(" | ")}`;
        state = after(before, command) ?? before;
        state.doc.check();
        expect(hasNoGaps(state), `${label} gave ${shownPage(state).join(" | ")}`).toBe(true);
        const keepsText = before.selection.empty || name !== "splitBlock";
        if (keepsText && name !== "deleteBlocks" && name !== "duplicateBlocks") {
          expect(letters(state), label).toBe(letters(before));
        }
      }
    }
  });

  /** The ids of a block and of what is below it, with their depth from there. */
  function family(state: EditorState, id: string | null): string[] {
    const blocks = readBlocks(state.doc);
    const root = blocks.find(({ node }) => idOf(node) === id);
    if (!root) return [];
    return blocks
      .slice(root.index, subtreeEnd(blocks, root.index))
      .map(({ node, indent: level }) => `${level - root.indent} ${idOf(node) ?? ""}`);
  }

  it("that move a block move what is shown below it, also where a merge left gaps", () => {
    for (let seed = 1; seed <= 1500; seed++) {
      const rng = new Rng(seed);
      const page = randomPage(rng, { gaps: true });
      const index = rng.int(page.doc.childCount);
      const block = readBlocks(page.doc)[index];
      const before = block?.node.isTextblock ? selecting(page, [index, 0]) : page;
      const moved = before === page ? 0 : index;
      const drop = moveBlock(moved, {
        before: rng.int(page.doc.childCount + 1),
        indent: rng.int(4),
      });
      if (!readBlocks(page.doc)[moved]?.node.isTextblock) continue;
      const [name, command] = rng.pick(Object.entries({ moveUp, moveDown, drop }));
      const id = idOf(page.doc.child(moved));
      const next = after(before, command);
      if (!next) continue;
      const label = `seed ${seed}, ${name} of ${id ?? ""} on ${shownPage(before).join(" | ")}`;
      expect(family(next, id), label).toEqual(family(before, id));
    }
  });
});

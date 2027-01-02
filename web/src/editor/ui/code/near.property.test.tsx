import { act } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import { expect, it, vi } from "vitest";

import { holdNear } from "@/test/near";
import { tokenize } from "@/ui/shown/code/tokenizer";

import { deleteBlocks, duplicateBlocks, moveBlock, moveDown, moveUp } from "../../flat/moving";
import { flipToggle } from "../../flat/outlinePlugin";
import { splitBlock } from "../../flat/text";
import { type Target, turnInto } from "../../flat/turnInto";
import { freeEditors } from "../../fuzz/free";
import { Rng } from "../../fuzz/rng";
import { type OpenPage, run } from "../testing";
import { closeCodePages, closeCodePagesAfterEach, openCodePair } from "./testing";

closeCodePagesAfterEach();

/** Many more of them: `VITE_ROUNDS=1000`, and then others with `VITE_FROM=1000`. */
const rounds = Number(import.meta.env["VITE_ROUNDS"] ?? 25);
const first = Number(import.meta.env["VITE_FROM"] ?? 0);

const codes = ({ editor }: OpenPage) => [
  ...editor.view.dom.querySelectorAll<HTMLElement>('[data-block="codeBlock"]'),
];

/** The pictures of a page, one after the other, when the test says so. */
function holdFrames() {
  let waiting: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => waiting.push(frame));
  vi.stubGlobal("cancelAnimationFrame", () => undefined);
  return () => {
    for (let picture = 0; picture < 100 && waiting.length > 0; picture += 1) {
      const now = waiting;
      waiting = [];
      act(() => now.forEach((frame) => frame(0)));
    }
  };
}

type Deed = (page: OpenPage, rng: Rng) => void;
const choose: Deed = ({ editor }, rng) => {
  const { state, view } = editor;
  let pos = 0;
  for (let at = rng.int(state.doc.childCount); at > 0; at -= 1)
    pos += state.doc.child(at - 1).nodeSize;
  const isWhole = rng.chance(0.3);
  const at = TextSelection.near(state.doc.resolve(pos + 1));
  view.dispatch(state.tr.setSelection(isWhole ? NodeSelection.create(state.doc, pos) : at));
};
const code = (rng: Rng) => ({
  type: "codeBlock",
  attrs: { language: rng.pick(["rust", "python", null]) },
  content: [{ type: "text", text: `let a = ${rng.int(99)}; # it` }],
});

const KINDS: readonly Target[] = [
  { kind: "paragraph" },
  { kind: "heading", level: 1 },
  { kind: "toggle" },
];

const DEEDS: Deed[] = [
  choose,
  choose,
  (page) => run(page, moveUp),
  (page) => run(page, moveDown),
  (page, rng) => {
    const count = page.editor.state.doc.childCount;
    run(page, moveBlock(rng.int(count), { before: rng.int(count + 1), indent: 0 }));
  },
  (page) => run(page, deleteBlocks),
  (page) => run(page, duplicateBlocks),
  (page) => run(page, splitBlock),
  (page, rng) => run(page, turnInto(rng.pick(KINDS))),
  (page, rng) => run(page, flipToggle(rng.int(page.editor.state.doc.childCount))),
  // In the place of whatever is selected, which can be another block of code.
  ({ editor }, rng) => {
    const { state, view } = editor;
    view.dispatch(state.tr.replaceSelectionWith(state.schema.nodeFromJSON(code(rng))));
  },
  ({ editor }, rng) => void editor.commands.insertContent(code(rng)),
  ({ editor }, rng) => void editor.commands.insertContent(` ${rng.int(99)} `),
  ({ editor }) => void editor.commands.undo(),
  ({ editor }) => void editor.commands.redo(),
];

/** The code on the page that looks as if nobody had read it, though it is near the screen. */
function plain({ editor }: OpenPage): string[] {
  const elements = [...editor.view.dom.children];
  return editor.state.doc.children.flatMap((node, index) => {
    const language: unknown = node.attrs["language"];
    if (node.type.name !== "codeBlock") return [];
    if (language !== "rust" && language !== "python") return [];
    const wanted = tokenize(language, node.textContent).map(({ from, to }) =>
      node.textContent.slice(from, to),
    );
    const drawn = [...(elements[index]?.querySelectorAll("code [class^=tok-]") ?? [])];
    const has = drawn.map(({ textContent }) => textContent).join("|");
    return has === wanted.join("|") ? [] : [node.textContent];
  });
}

type Near = ReturnType<typeof holdNear>;

/** All is near. A browser says so once of an element, and nothing more while it stays there. */
function browser(near: Near, pages: readonly OpenPage[]) {
  const nextPictures = holdFrames();
  const said = new WeakSet<Element>();
  const say = (element: Element) => {
    if (said.has(element) || !near.isWatched(element)) return;
    said.add(element);
    act(() => near.say(element, true));
  };
  return async () => {
    for (let time = 0; time < 3; time += 1) {
      nextPictures();
      await act(() => Promise.resolve());
      pages.flatMap(codes).forEach(say);
    }
    nextPictures();
  };
}

/** What is plain on the pages of two people after any of what they do. */
async function play(seed: number, near: Near): Promise<string[]> {
  const rng = new Rng(seed);
  const { a, b, sync } = openCodePair(["text", "codeBlock:let a = 1;", "codeBlock:x", "toggle:t"]);
  const look = browser(near, [a, b]);
  const found = () => [...plain(a), ...plain(b)];
  a.editor.commands.insertContent({ ...code(rng), attrs: { language: "rust" } });
  sync();
  await vi.waitFor(async () => {
    await look();
    expect(found()).toEqual([]);
  });
  for (let step = 0; step < 25; step += 1) {
    const at = rng.int(DEEDS.length);
    act(() => DEEDS[at]?.(rng.pick([a, b]), rng));
    if (rng.chance(0.5)) sync();
    await look();
    if (found().length > 0) return [`step ${step}, deed ${at}: ${found().join()}`];
  }
  closeCodePages();
  await freeEditors();
  return [];
}

it("has its colours soon wherever it is near the screen, however it came there", async () => {
  const near = holdNear();
  for (let seed = first; seed < first + rounds; seed += 1) {
    expect(await play(seed, near), `seed ${seed}`).toEqual([]);
  }
});

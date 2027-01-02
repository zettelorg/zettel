import { act, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { drawn } from "@/test/drawn";
import { holdNear } from "@/test/near";
import { tokenize } from "@/ui/shown/code/tokenizer";
import type { Tokenize } from "@/ui/shown/code/tokens";

import { readBlocks } from "../../flat/model";
import { moveUp } from "../../flat/moving";
import { caretAt, type OpenPage, run, typeText } from "../testing";
import { closeCodePagesAfterEach, openCodePage } from "./testing";

closeCodePagesAfterEach();

const codes = ({ editor }: OpenPage) => [
  ...editor.view.dom.querySelectorAll<HTMLElement>('[data-block="codeBlock"]'),
];
const code = (page: OpenPage, at: number): HTMLElement => {
  const one = codes(page)[at];
  if (!one) throw new Error(`There is no code block ${at}`);
  return one;
};
/** Which of the blocks have colours. */
const coloured = (page: OpenPage) =>
  codes(page).map((one) => one.querySelector("code [class^=tok-]") !== null);

/** A page of code in Rust, which a browser that the test plays has drawn. */
async function pageOfCode(count: number) {
  const near = holdNear();
  const reads = vi.fn<Tokenize>(tokenize);
  const lines = Array.from({ length: count }, (_, at) => `codeBlock:let a = ${at};`);
  const page = openCodePage(lines, { load: () => Promise.resolve(reads) });
  act(() => {
    const { state, view } = page.editor;
    const tr = readBlocks(state.doc).reduce(
      (all, { pos }) => all.setNodeAttribute(pos, "language", "rust"),
      state.tr,
    );
    view.dispatch(tr);
  });
  await waitFor(() => expect(near.isWatched(code(page, count - 1))).toBe(true));
  return { page, near, reads };
}

it("is read only near the screen, one block in a picture of the page", async () => {
  const { page, near, reads } = await pageOfCode(4);
  await drawn();
  expect(reads).not.toHaveBeenCalled();
  act(() => [1, 2, 3].forEach((at) => near.say(code(page, at), true)));
  // Whoever goes past a block waits for nothing.
  act(() => near.say(code(page, 3), false));
  await act(() => new Promise<void>((done) => requestAnimationFrame(() => done())));
  expect(reads).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(coloured(page)).toEqual([false, true, true, false]));
  // What has its colours keeps them.
  act(() => near.say(code(page, 1), false));
  act(() => near.say(code(page, 1), true));
  await drawn();
  expect(reads).toHaveBeenCalledTimes(2);
});

it("keeps its colours through a change, and one that was never near has none after it", async () => {
  const { page, near } = await pageOfCode(3);
  act(() => near.say(code(page, 1), true));
  await waitFor(() => expect(coloured(page)).toEqual([false, true, false]));
  caretAt(page, [1, 10]);
  typeText(page, "0");
  expect(coloured(page)).toEqual([false, true, false]);
  caretAt(page, [2, 10]);
  typeText(page, "0");
  expect(coloured(page)).toEqual([false, true, false]);
  run(page, moveUp);
  expect(coloured(page)).toEqual([false, false, true]);
  // The moved one is watched where it is now.
  await waitFor(() => expect(near.isWatched(code(page, 1))).toBe(true));
  act(() => near.say(code(page, 1), true));
  await waitFor(() => expect(coloured(page)).toEqual([false, true, true]));
});

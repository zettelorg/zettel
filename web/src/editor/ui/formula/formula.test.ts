import { act, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { focusText } from "../../focusText";
import { storedPage } from "../../fuzz/seed";
import {
  caretAt,
  closePagesAfterEach,
  type OpenPage,
  openPage,
  openPair,
  openStored,
  press,
  typeText,
} from "../testing";

closePagesAfterEach();

const drawn = ({ editor }: OpenPage) =>
  [...editor.view.dom.querySelectorAll(".formula")].map(
    (one) => one.querySelector("math")?.textContent,
  );
const sources = ({ editor }: OpenPage) =>
  [...editor.view.dom.querySelectorAll(".formula-source:not(.is-drawn)")].map(
    ({ textContent }) => textContent,
  );

/** A page that begins with a formula. */
const FIRST = storedPage([
  {
    type: "textBlock",
    attrs: { id: "f" },
    content: [{ type: "text", text: "x^2", marks: [{ type: "math" }] }],
  },
  { type: "textBlock", attrs: { id: "n" }, content: [{ type: "text", text: "next" }] },
]);

/** A page on which somebody has typed a formula and words behind it. */
async function withFormula(): Promise<OpenPage> {
  const page = openPage(["", "next"]);
  caretAt(page, [0, 0]);
  typeText(page, "So $$x^2$$ it is, for $5 and $6");
  await waitFor(() => expect(drawn(page)).toEqual(["x2"]));
  return page;
}

it("is what stands between two signs, and words behind it are words", async () => {
  const page = await withFormula();
  const line = page.editor.state.doc.child(0);
  const pieces = line.children.map(({ text, marks }) => [text, marks.map(({ type }) => type.name)]);
  expect(pieces).toEqual([
    ["So ", []],
    ["x^2", ["math"]],
    [" it is, for $5 and $6", []],
  ]);
});

it("is its source while the caret is in it, and what it says for everybody else", async () => {
  const page = await withFormula();
  expect(sources(page)).toEqual([]);
  caretAt(page, [0, 4]);
  expect(sources(page)).toEqual(["x^2"]);
  expect(drawn(page)).toEqual([]);
  caretAt(page, [1, 0]);
  expect(sources(page)).toEqual([]);
  // A press on it opens it again, with the caret at its end.
  act(() => {
    const formula = page.editor.view.dom.querySelector(".formula");
    formula?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
  });
  expect(sources(page)).toEqual(["x^2"]);
  typeText(page, "+1");
  expect(page.editor.state.doc.child(0).child(1).text).toBe("x^2+1");
});

it("is its source as long as the caret is right behind it, for the letter that comes next", async () => {
  const page = openPage(["", "next"]);
  caretAt(page, [0, 0]);
  typeText(page, "$$x^2$$");
  await waitFor(() => expect(sources(page)).toEqual(["x^2"]));
  typeText(page, " ");
  await waitFor(() => expect(drawn(page)).toEqual(["x2"]));
  expect(page.editor.state.doc.child(0).textContent).toBe("x^2 ");
});

it("is drawn by the change of the text itself, and by no second one after it", async () => {
  const page = await withFormula();
  const changes = vi.fn();
  page.editor.on("transaction", changes);
  typeText(page, "!");
  expect(changes).toHaveBeenCalledTimes(1);
});

it("is drawn at the start of a page until somebody is in the text", async () => {
  const page = openStored(FIRST);
  await waitFor(() => expect(drawn(page)).toEqual(["x2"]));
  // Where the selection of a page is that nobody has been on.
  caretAt(page, [0, 0], [0, 0], { focus: false });
  expect(sources(page)).toEqual([]);
  // As the key Tab does it: the focus, and the caret where it was.
  act(() => void page.editor.view.dom.dispatchEvent(new FocusEvent("focus")));
  await waitFor(() => expect(sources(page)).toEqual(["x^2"]));
  caretAt(page, [1, 0]);
  expect(sources(page)).toEqual([]);
});

it("is not opened on the way by a press that puts the caret elsewhere", async () => {
  const page = openStored(FIRST);
  await waitFor(() => expect(drawn(page)).toEqual(["x2"]));
  const seen: string[][] = [];
  page.editor.on("transaction", () => void seen.push(sources(page)));
  const { view } = page.editor;
  const { dom } = view;
  // The browser says where that was a moment later.
  vi.spyOn(view, "posAtCoords").mockReturnValue(null);
  act(() => {
    dom.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    dom.dispatchEvent(new FocusEvent("focus"));
  });
  caretAt(page, [1, 0]);
  await new Promise(requestAnimationFrame);
  expect(seen.flat()).toEqual([]);
  expect(seen.length).toBeGreaterThan(0);
});

it("never opens for somebody who may only read", async () => {
  const page = await withFormula();
  act(() => page.editor.setEditable(false));
  caretAt(page, [0, 4]);
  expect(sources(page)).toEqual([]);
});

it("is text that two people write in", () => {
  const { a: ana, b: ben, sync } = openPair(["", "b"]);
  caretAt(ana, [0, 0]);
  typeText(ana, "$$ab$$");
  sync();
  caretAt(ana, [0, 0]);
  typeText(ana, "1");
  caretAt(ben, [0, 2], [0, 2], { focus: false });
  typeText(ben, "2");
  sync();
  const both = [ana, ben].map(({ editor }) => editor.state.doc.child(0).textContent);
  expect(both).toEqual(["1ab2", "1ab2"]);
});

it("is a block behind two signs and a space", () => {
  const page = openPage([""]);
  caretAt(page, [0, 0]);
  typeText(page, "$$ ");
  expect(page.editor.state.doc.child(0).attrs["language"]).toBe("math");
  expect(press(page, "Mod-z")).toBe(true);
});

it("shows its source at once to whoever comes into it with the keyboard, before the first letter", async () => {
  const page = openStored(FIRST);
  await waitFor(() => expect(drawn(page)).toEqual(["x2"]));
  act(() => focusText(page.editor));
  expect(sources(page)).toEqual(["x^2"]);
});

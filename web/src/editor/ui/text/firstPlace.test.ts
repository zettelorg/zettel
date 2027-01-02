import type { JSONContent } from "@tiptap/core";
import { act } from "@testing-library/react";
import { NodeSelection } from "@tiptap/pm/state";
import { describe, expect, it, vi } from "vitest";

import { leftAt } from "../../caretLeft";
import { focusText } from "../../focusText";
import { flipToggle } from "../../flat/outlinePlugin";
import { storedPage } from "../../fuzz/seed";
import { BlockSelection } from "../select/blockSelection";
import {
  caretAt,
  closePagesAfterEach,
  type OpenPage,
  openPage,
  openStored,
  press,
} from "../testing";

closePagesAfterEach();

const line = (text: string, attrs: object = {}, marks?: JSONContent["marks"]) => ({
  type: "textBlock",
  attrs: { id: `l${text}`, ...attrs },
  content: text === "" ? [] : [{ type: "text", text, ...(marks && { marks }) }],
});
const code = (text: string, attrs: object = {}) => ({
  type: "codeBlock",
  attrs: { id: `c${text}`, ...attrs },
  content: [{ type: "text", text }],
});
const PAGE = "0190b2f0-7c3a-7e4b-9a51-0242ac120001";
const href = "https://example.org/";
const cell = (text: string) => ({ type: "tableCell", content: [{ type: "text", text }] });

/** Which text the caret is at the start of, or what else is selected. */
function place({ editor }: OpenPage): string {
  const { selection } = editor.state;
  const { $head } = selection;
  if (selection instanceof BlockSelection) return `chosen ${selection.headIndex}`;
  return $head.parent.inlineContent && $head.parentOffset === 0 ? $head.parent.textContent : "none";
}

describe("whoever comes into the text with the keyboard alone", () => {
  it.each([
    ["a line", [line("One")], "One"],
    ["an empty line", [line(""), line("Two")], ""],
    ["a formula", [line("x^2", {}, [{ type: "math" }])], "x^2"],
    ["code", [code("let a;"), line("Two")], "let a;"],
    ["a divider", [{ type: "divider", attrs: { id: "d" } }, line("Two")], "Two"],
    ["a picture", [{ type: "image", attrs: { id: "i", alt: "A lake" } }, line("Two")], "Two"],
    ["a file", [{ type: "file", attrs: { id: "f", name: "a.txt" } }, line("Two")], "Two"],
    [
      "a database",
      [{ type: "databaseBlock", attrs: { id: "b", pageId: PAGE } }, line("Two")],
      "Two",
    ],
    ["the headings", [{ type: "contents", attrs: { id: "h" } }, line("Two")], "Two"],
    [
      "a table",
      [
        {
          type: "table",
          attrs: { id: "t" },
          content: [{ type: "tableRow", content: [cell("Milk"), cell("Bread")] }],
        },
        line("Two"),
      ],
      "Milk",
    ],
    ["a diagram", [code("graph TD;", { language: "mermaid" }), line("Two")], "Two"],
    ["a formula of its own", [code("x^2", { language: "math" }), line("Two")], "Two"],
    [
      "a link with a preview",
      [line("Film", { kind: "link_preview" }, [{ type: "link", attrs: { href } }]), line("Two")],
      "Two",
    ],
    ["nothing but a divider", [{ type: "divider", attrs: { id: "d" } }], "chosen 0"],
  ])(
    "has the caret in the first place for it on a page that begins with %s",
    (_, blocks, wanted) => {
      const page = openStored(storedPage(blocks));
      expect(place(page)).toBe("none");
      act(() => focusText(page.editor));
      expect(place(page)).toBe(wanted);
    },
  );

  it("is in the line of a folded heading, which stays folded", () => {
    const page = openPage(["heading:Plan", "below", "heading:Later"]);
    act(() => void flipToggle(0)(page.editor.state, (tr) => page.editor.view.dispatch(tr)));
    act(() => focusText(page.editor));
    expect(place(page)).toBe("Plan");
    expect(page.editor.view.dom.children[1]).toHaveAttribute("hidden");
  });

  it("finds the place that somebody was at", () => {
    const page = openPage(["One", "Two"]);
    caretAt(page, [1, 0], [1, 0], { focus: false });
    act(() => focusText(page.editor));
    expect(place(page)).toBe("Two");
  });

  it("is there with the next key, after a press that led to no place", () => {
    const page = openPage(["One"]);
    const { view } = page.editor;
    vi.spyOn(view, "posAtCoords").mockReturnValue(null);
    act(() => void view.dom.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
    act(() => focusText(page.editor));
    expect(place(page)).toBe("none");
    press(page, "Shift");
    expect(place(page)).toBe("One");
  });

  it("has no caret where they may only read", () => {
    const page = openPage(["One"]);
    act(() => page.editor.setEditable(false));
    act(() => void page.editor.view.dom.dispatchEvent(new FocusEvent("focus")));
    expect(place(page)).toBe("none");
  });
});

it("has nothing to keep of a place that is in no text, such as a picture", () => {
  const page = openStored(storedPage([{ type: "image", attrs: { id: "i", alt: "A lake" } }]));
  const { state, view } = page.editor;
  expect(leftAt(page.editor)).toBeNull();
  act(() => view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, 0))));
  expect(leftAt(page.editor)).toBeNull();
});

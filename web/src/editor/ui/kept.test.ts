import { expect, it } from "vitest";

import { keep, type Kept, rangeOf } from "./kept";
import { caretAt, closePagesAfterEach, openPair, press, typeText, type OpenPage } from "./testing";

closePagesAfterEach();

/** The text of the stretch as it is now, or null when it is gone. */
function textOf({ editor }: OpenPage, kept: Kept | null): string | null {
  const range = rangeOf(editor.state, kept);
  return range && editor.state.doc.textBetween(range.from, range.to);
}

it("follows its text through what somebody else writes before it, in it and behind it", () => {
  const { a, b, sync } = openPair(["read the docs today"]);
  const kept = keep(a.editor.state, { from: 10, to: 14 });
  expect(textOf(a, kept)).toBe("docs");
  const type = (offset: number, text: string) => {
    caretAt(b, [0, offset], [0, offset], { focus: false });
    typeText(b, text);
    sync();
  };
  type(0, "Please ");
  expect(textOf(a, kept)).toBe("docs");
  // Right in front of it and right behind it is outside it; in the middle is inside.
  type(16, "new ");
  type(24, "!");
  expect(textOf(a, kept)).toBe("docs");
  type(22, "-");
  expect(textOf(a, kept)).toBe("do-cs");
});

it("survives a block that is moved or split, and is gone when its text is", () => {
  const { a, b, sync } = openPair(["first", "read the docs"]);
  const kept = keep(a.editor.state, { from: 17, to: 21 });
  expect(textOf(a, kept)).toBe("docs");
  caretAt(b, [1, 0], [1, 0], { focus: false });
  press(b, "Mod-Shift-ArrowUp");
  sync();
  expect(textOf(a, kept)).toBe("docs");
  caretAt(b, [0, 9], [0, 13], { focus: false });
  press(b, "Backspace");
  sync();
  expect(a.editor.state.doc.firstChild?.textContent).toBe("read the ");
  expect(rangeOf(a.editor.state, kept)).toBeNull();
});

it("finds its words again in a block that somebody moved, which is written anew", () => {
  const { a, b, sync } = openPair(["one", "read the docs today", "two", "three"]);
  const kept = keep(a.editor.state, { from: 15, to: 19 });
  expect(textOf(a, kept)).toBe("docs");
  // The moved block is the one the binding deletes and writes again: its letters are new ones.
  caretAt(b, [1, 0], [1, 0], { focus: false });
  press(b, "Mod-Shift-ArrowDown");
  press(b, "Mod-Shift-ArrowDown");
  sync();
  expect(a.editor.state.doc.child(3).textContent).toBe("read the docs today");
  const range = rangeOf(a.editor.state, kept);
  expect(textOf(a, kept)).toBe("docs");
  expect(range && a.editor.state.doc.resolve(range.from).index(0)).toBe(3);
});

it("finds its words in the new block when somebody splits the line before them", () => {
  const { a, b, sync } = openPair(["read the docs today"]);
  const kept = keep(a.editor.state, { from: 10, to: 14 });
  caretAt(b, [0, 9], [0, 9], { focus: false });
  press(b, "Enter");
  sync();
  expect(a.editor.state.doc.child(1).textContent).toBe("docs today");
  const range = rangeOf(a.editor.state, kept);
  expect(textOf(a, kept)).toBe("docs");
  expect(range && a.editor.state.doc.resolve(range.from).index(0)).toBe(1);
});

it("takes the nearest of the same words in its block, and none when it cannot tell", () => {
  const { a, b, sync } = openPair(["docs and docs", "x", "y"]);
  const kept = keep(a.editor.state, { from: 10, to: 14 });
  caretAt(b, [0, 0], [0, 0], { focus: false });
  press(b, "Mod-Shift-ArrowDown");
  press(b, "Mod-Shift-ArrowDown");
  sync();
  const range = rangeOf(a.editor.state, kept);
  expect(range && a.editor.state.doc.resolve(range.from).parentOffset).toBe(9);
  // The block is deleted, and the same words stand in two others: nobody can say which were meant.
  const gone = openPair(["read docs", "docs", "more docs"]);
  const lost = keep(gone.a.editor.state, { from: 6, to: 10 });
  caretAt(gone.b, [0, 0], [0, 0], { focus: false });
  press(gone.b, "Escape");
  press(gone.b, "Delete");
  gone.sync();
  expect(rangeOf(gone.a.editor.state, lost)).toBeNull();
});

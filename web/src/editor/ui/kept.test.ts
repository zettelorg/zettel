import { expect, it } from "vitest";

import { keep, type Kept, placeOf, rangeOf } from "./kept";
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
  expect(placeOf(a.editor.state, kept)).toBe(rangeOf(a.editor.state, kept)?.from);
  caretAt(b, [0, 9], [0, 13], { focus: false });
  press(b, "Backspace");
  sync();
  expect(a.editor.state.doc.firstChild?.textContent).toBe("read the ");
  expect(rangeOf(a.editor.state, kept)).toBeNull();
});

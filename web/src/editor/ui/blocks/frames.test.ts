import { expect, it } from "vitest";

import { pageOf } from "../../fuzz/page";
import { caretAt, closePagesAfterEach, openPage, openPair, press, typeText } from "../testing";
import { readFrames } from "./frames";

closePagesAfterEach();

const looks = (...lines: string[]) => Object.fromEntries(readFrames(pageOf(...lines).doc));

it("tells the blocks below a callout or a quote that they are in it, and the last one that it ends it", () => {
  expect(looks("callout:a", ">b", ">>c", "d")).toEqual({
    0: { "data-frame-open": "" },
    1: { "data-frame": "callout", style: "--frame-indent: 0" },
    2: { "data-frame": "callout", style: "--frame-indent: 0", "data-frame-end": "" },
  });
  expect(looks("a", ">quote:b", ">>c", ">d")).toEqual({
    1: { "data-frame-open": "" },
    2: { "data-frame": "quote", style: "--frame-indent: 1", "data-frame-end": "" },
  });
});

it("leaves a callout without children, and a page without frames, alone", () => {
  expect(looks("callout:a", "b")).toEqual({});
  expect(looks("a", ">b")).toEqual({});
});

it("draws a block with the frame nearest to it, and ends both where both end", () => {
  expect(looks("quote:a", ">callout:b", ">>c")).toEqual({
    0: { "data-frame-open": "" },
    1: { "data-frame": "quote", style: "--frame-indent: 0", "data-frame-open": "" },
    2: { "data-frame": "callout", style: "--frame-indent: 1", "data-frame-end": "" },
  });
});

it("follows the page: a block that moves in is drawn in the frame, also for somebody else", () => {
  const { a, b, sync } = openPair(["callout:a", "b"]);
  const second = (page: typeof a) => page.editor.view.dom.children.item(1);
  expect(second(a)?.getAttribute("data-frame")).toBeNull();
  caretAt(a, [1, 0]);
  press(a, "Tab");
  expect(second(a)?.getAttribute("data-frame")).toBe("callout");
  expect(second(a)?.hasAttribute("data-frame-end")).toBe(true);
  sync();
  expect(second(b)?.getAttribute("data-frame")).toBe("callout");
  // What the other person types in it arrives as a new block, which is still drawn in the frame.
  caretAt(b, [1, 1], [1, 1], { focus: false });
  typeText(b, "!");
  sync();
  expect(second(a)?.textContent).toBe("b!");
  expect(second(a)?.getAttribute("data-frame")).toBe("callout");
});

it("keeps what it drew while somebody types", () => {
  const page = openPage(["callout:a", ">b"]);
  const child = page.editor.view.dom.children.item(1);
  caretAt(page, [1, 1]);
  typeText(page, "c");
  expect(page.editor.view.dom.children.item(1)).toBe(child);
  expect(child?.getAttribute("data-frame")).toBe("callout");
});

import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AllSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { caret, caretAt, press, shown, typeText, type OpenPage } from "../testing";
import { closeCodePagesAfterEach, openCodePage } from "./testing";

closeCodePagesAfterEach();

const code = ({ editor }: OpenPage, index = 0) => {
  const block = editor.view.dom.querySelectorAll<HTMLElement>('[data-block="codeBlock"]')[index];
  if (!block) throw new Error(`There is no code block ${index}`);
  return block;
};

describe("code that is wider than its block", () => {
  const stopOf = (page: OpenPage) => {
    const stop = code(page).querySelector<HTMLElement>("pre > button");
    if (!stop) throw new Error("The code has no stop for the Tab key");
    return stop;
  };

  it("has a stop for the Tab key inside what scrolls, with a name, that is no text", () => {
    const page = openCodePage(["codeBlock:x"]);
    const stop = stopOf(page);
    expect(stop.tabIndex).toBe(0);
    expect(stop).toHaveAccessibleName(/^Code\. The arrow keys scroll it, and Enter/);
    expect(stop.contentEditable).toBe("false");
    // The code itself is no stop: a click on it has to give the focus to the text.
    expect(code(page).querySelector("pre")?.hasAttribute("tabindex")).toBe(false);
    expect(code(page).querySelector("code")?.hasAttribute("tabindex")).toBe(false);
    expect(shown(page)).toEqual(["codeBlock:x"]);
  });

  it("is scrolled with the arrow keys at that stop, which keeps the focus", () => {
    const page = openCodePage(["codeBlock:let x"]);
    const stop = stopOf(page);
    const pre = code(page).querySelector("pre");
    if (!pre) throw new Error("The code has no frame");
    Object.defineProperty(pre, "scrollWidth", { value: 100 });
    caretAt(page, [0, 2]);
    act(() => stop.focus());
    expect(fireEvent.keyDown(stop, { key: "ArrowRight" })).toBe(false);
    expect(pre.scrollLeft).toBe(40);
    fireEvent.keyDown(stop, { key: "End" });
    expect(pre.scrollLeft).toBe(100);
    fireEvent.keyDown(stop, { key: "ArrowLeft" });
    expect(pre.scrollLeft).toBe(60);
    fireEvent.keyDown(stop, { key: "Home" });
    expect(pre.scrollLeft).toBe(0);
    // Any other key is left alone, and none of them is typed into the code.
    expect(fireEvent.keyDown(stop, { key: "a" })).toBe(true);
    expect(stop).toHaveFocus();
    expect(caret(page)).toEqual([0, 2]);
    expect(shown(page)).toEqual(["codeBlock:let x"]);
  });

  it("is entered from that stop with Enter: the caret is in the code, where it was or at its end", async () => {
    const page = openCodePage(["above", "codeBlock:let x"]);
    caretAt(page, [0, 2]);
    act(() => stopOf(page).focus());
    await userEvent.keyboard("{Enter}");
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(caret(page)).toEqual([1, 5]);
    caretAt(page, [1, 3]);
    act(() => stopOf(page).focus());
    await userEvent.keyboard(" ");
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(caret(page)).toEqual([1, 3]);
    typeText(page, "!");
    expect(shown(page)).toEqual(["above", "codeBlock:let! x"]);
  });

  it("is only scrolled on a page that may only be read, and the stop says so", async () => {
    const page = openCodePage(["codeBlock:let x"]);
    const stop = stopOf(page);
    act(() => page.editor.setEditable(false));
    act(() => stop.focus());
    expect(stop).toHaveAccessibleName("Code. The arrow keys scroll it.");
    await userEvent.keyboard("{Enter}");
    expect(stop).toHaveFocus();
    expect(page.editor.view.hasFocus()).toBe(false);
  });
});

describe("code whose long lines are broken", () => {
  const button = () => screen.getByRole("button", { name: "Wrap lines" });

  it("says so with a pressed button, which lets them scroll again", async () => {
    const page = openCodePage(["codeBlock:let x"]);
    caretAt(page, [0, 5]);
    expect(await screen.findByRole("button", { name: "Wrap lines" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    await userEvent.click(button());
    expect(button()).toHaveAttribute("aria-pressed", "true");
    expect(code(page)).toHaveAttribute("data-long-lines", "wrap");
    // Whoever pressed it goes on writing where they were.
    typeText(page, "!");
    expect(shown(page)).toEqual(["codeBlock:let x!"]);
    await userEvent.click(button());
    expect(code(page)).not.toHaveAttribute("data-long-lines");
  });

  it("has nothing to scroll, and the stop in front of it does not promise that", async () => {
    const page = openCodePage(["codeBlock:let x"]);
    await userEvent.click(await screen.findByRole("button", { name: "Wrap lines" }));
    const stop = code(page).querySelector<HTMLElement>("pre > button");
    act(() => stop?.focus());
    expect(stop).toHaveAccessibleName("Code. Enter puts the caret in it.");
    act(() => stop?.blur());
    act(() => page.editor.setEditable(false));
    act(() => stop?.focus());
    expect(stop).toHaveAccessibleName("Code");
    // How it is shown is the page's, so a reader has no button for it.
    expect(screen.queryByRole("button", { name: "Wrap lines" })).toBeNull();
  });
});

describe("keys in code", () => {
  it("Tab is a tab at the caret", () => {
    const page = openCodePage(["codeBlock:ab"]);
    caretAt(page, [0, 1]);
    expect(press(page, "Tab")).toBe(true);
    expect(shown(page)).toEqual(["codeBlock:a\tb"]);
    expect(caret(page)).toEqual([0, 2]);
  });

  it("Tab and Shift-Tab move every selected line, and not one that is only touched", () => {
    const page = openCodePage(["codeBlock:a\nb\nc"]);
    caretAt(page, [0, 0], [0, 4]);
    press(page, "Tab");
    expect(shown(page)).toEqual(["codeBlock:\ta\n\tb\nc"]);
    press(page, "Shift-Tab");
    expect(shown(page)).toEqual(["codeBlock:a\nb\nc"]);
  });

  it("Shift-Tab takes a tab or up to four spaces from the line with the caret", () => {
    const page = openCodePage(["codeBlock:      a\n\t\tb\nc"]);
    caretAt(page, [0, 7]);
    press(page, "Shift-Tab");
    expect(shown(page)).toEqual(["codeBlock:  a\n\t\tb\nc"]);
    press(page, "Shift-Tab");
    caretAt(page, [0, 4]);
    press(page, "Shift-Tab");
    expect(shown(page)).toEqual(["codeBlock:a\n\tb\nc"]);
    // With nothing to take away the key does nothing, and does not move the block either.
    caretAt(page, [0, 5]);
    expect(press(page, "Shift-Tab")).toBe(true);
    expect(shown(page)).toEqual(["codeBlock:a\n\tb\nc"]);
  });

  it("Mod-A selects the code of the block, and leaves the page to the next Mod-A", () => {
    const page = openCodePage(["a", "codeBlock:let x;"]);
    caretAt(page, [1, 2]);
    expect(press(page, "Mod-a")).toBe(true);
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("let x;");
    press(page, "Mod-a");
    expect(page.editor.state.selection).toBeInstanceOf(AllSelection);
  });

  it("are the keys of any block outside code", () => {
    const page = openCodePage(["a", "b"]);
    caretAt(page, [1, 0]);
    press(page, "Tab");
    expect(shown(page)).toEqual(["a", ">b"]);
  });
});

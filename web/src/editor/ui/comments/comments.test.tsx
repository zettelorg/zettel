import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { bodyOf } from "../../collab/body";
import { closedToggles, flipToggle } from "../../flat/outlinePlugin";
import { caret, caretAt, closePagesAfterEach, press, run, shown, typeText } from "../testing";

import {
  first,
  second,
  open,
  looking,
  mark,
  highlights,
  words,
  bar,
  comment,
  lettersBetween,
  placeIn,
} from "./testing";

closePagesAfterEach();

describe("a comment on marked text", () => {
  it("begins with the button of the bar: the words are known, stand out, and are no longer marked", async () => {
    const { page, words: asked, tell } = await open(["hello wide world"]);
    caretAt(page, [0, 6], [0, 10]);
    await comment();
    expect(asked().quote).toBe("wide");
    expect(screen.queryByRole("toolbar")).toBeNull();
    expect(page.editor.state.selection.empty).toBe(true);
    tell({ doing: { is: "writing", words: asked() } });
    expect(document.querySelector(".commented-now")).toHaveTextContent(/^wide$/);
    // What is written meanwhile, before the words and in front of them, moves them and is none of them.
    caretAt(page, [0, 0]);
    typeText(page, "Oh, ");
    caretAt(page, [0, 10]);
    typeText(page, "very ");
    expect(document.querySelector(".commented-now")).toHaveTextContent(/^wide$/);
    tell({ doing: { is: "nothing" } });
    expect(document.querySelector(".commented-now")).toBeNull();
  });

  it("is about the words as they are when it is sent, by the letters themselves", async () => {
    const { page, words: asked, text } = await open(["hello wide world"]);
    caretAt(page, [0, 6], [0, 10]);
    await comment();
    caretAt(page, [0, 8]);
    typeText(page, "-");
    const between = text().placesOf(asked());
    expect(lettersBetween(page, between?.start ?? "", between?.end ?? "")).toBe("wi-de");
    expect(between?.start).toMatch(/^(?:[0-9a-f]{2})+$/);
  });

  it("has no place once its words are gone, wherever else the page says the same", async () => {
    const {
      page,
      words: asked,
      text,
    } = await open(["wide or wide", "as wide as that", "wide or wide"]);
    caretAt(page, [0, 0], [0, 4]);
    await comment();
    act(() => void page.editor.commands.deleteRange({ from: 1, to: 5 }));
    expect(text().placesOf(asked())).toBeNull();
    // Nor does what somebody writes in their place take the comment, though it be the same letters.
    caretAt(page, [0, 0]);
    typeText(page, "Tall");
    expect(text().placesOf(asked())).toBeNull();
  });

  it("does not go to the only other place either, when its own whole line is deleted", async () => {
    const { page, words: asked, text } = await open(["see you Tuesday", "Tuesday", "end"]);
    caretAt(page, [0, 8], [0, 15]);
    await comment();
    const line = page.editor.state.doc.child(0).nodeSize;
    act(() => void page.editor.commands.deleteRange({ from: 0, to: line }));
    expect(shown(page)[0]).toBe("Tuesday");
    expect(text().placesOf(asked())).toBeNull();
  });

  it("follows its words when their line is moved, split and joined, which writes them anew", async () => {
    const { page, words: asked, text } = await open(["wide", "a wide b wide c", "end"]);
    const now = () => {
      const between = text().placesOf(asked());
      const letters = lettersBetween(page, between?.start ?? "", between?.end ?? "");
      const [line, offset] = placeIn(page, between?.start ?? "");
      return [letters, line, offset];
    };
    caretAt(page, [1, 9], [1, 13]);
    await comment();
    press(page, "Mod-Shift-ArrowDown");
    expect(shown(page)).toEqual(["wide", "end", "a wide b wide c"]);
    expect(now()).toEqual(["wide", "a wide b wide c", 9]);
    caretAt(page, [2, 7]);
    press(page, "Enter");
    expect(shown(page)).toEqual(["wide", "end", "a wide ", "b wide c"]);
    expect(now()).toEqual(["wide", "b wide c", 2]);
  });

  /** Marks words of a line, and begins a comment on them, which is being written from then on. */
  async function writing(lines: readonly string[], line: number, from: number, to: number) {
    const opened = await open(lines);
    const { page, words: asked, tell, text } = opened;
    caretAt(page, [line, from], [line, to]);
    await comment();
    tell({ doing: { is: "writing", words: asked() } });
    /** What stands out as being commented on, and the letters that the server would be sent. */
    const now = () => {
      const between = text().placesOf(asked());
      return [
        [...document.querySelectorAll(".commented-now")].map((one) => one.textContent).join(""),
        between && lettersBetween(page, between.start, between.end),
        between && placeIn(page, between.start)[0],
      ];
    };
    return { ...opened, now };
  }

  it("stays on its words, for the eye and for the server, when their line is divided and written in", async () => {
    const { page, now } = await writing(["The fox jumps over the lazy dog"], 0, 23, 27);
    caretAt(page, [0, 13]);
    press(page, "Enter");
    expect(now()).toEqual(["lazy", "lazy", " over the lazy dog"]);
    typeText(page, "now ");
    expect(now()).toEqual(["lazy", "lazy", "now  over the lazy dog"]);
    press(page, "Mod-z");
    press(page, "Mod-z");
    expect(shown(page)).toEqual(["The fox jumps over the lazy dog"]);
    expect(now()).toEqual(["lazy", "lazy", "The fox jumps over the lazy dog"]);
  });

  it("stays on them when their line is moved and written in, and joined to another one", async () => {
    const { page, now } = await writing(["The fox", "below"], 0, 4, 7);
    press(page, "Mod-Shift-ArrowDown");
    expect(shown(page)).toEqual(["below", "The fox"]);
    expect(now()).toEqual(["fox", "fox", "The fox"]);
    caretAt(page, [1, 7]);
    typeText(page, "!");
    expect(now()).toEqual(["fox", "fox", "The fox!"]);
    caretAt(page, [1, 0]);
    press(page, "Backspace");
    expect(shown(page)).toEqual(["belowThe fox!"]);
    expect(now()).toEqual(["fox", "fox", "belowThe fox!"]);
  });

  it.each([
    ["the line below begins with them", ["Notes", "Notes from Monday"], "line"],
    ["another line says the same", ["TODO", "x", "TODO"], "line"],
    ["the line below says the same", ["TODO", "TODO"], "text"],
  ])("goes to no other words when its own are deleted and %s", async (_why, lines, what) => {
    const { page, now } = await writing(lines, 0, 0, lines[0]?.length ?? 0);
    const line = page.editor.state.doc.child(0).nodeSize;
    const range = what === "line" ? { from: 0, to: line } : { from: 1, to: line - 1 };
    act(() => void page.editor.commands.deleteRange(range));
    expect(now()).toEqual(["", null, null]);
    // An undo brings back the words themselves.
    act(() => void page.editor.commands.undo());
    expect(now()).toEqual([lines[0], lines[0], lines[0]]);
  });

  it("marks the words again when it is given up", async () => {
    const { page, words: asked, text } = await open(["hello wide world"]);
    caretAt(page, [0, 6], [0, 10]);
    await comment();
    caretAt(page, [0, 0]);
    act(() => text().backTo(asked()));
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("wide");
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("begins with its key as well, and not without marked text", async () => {
    const { page, written } = await open(["hello"]);
    caretAt(page, [0, 2]);
    expect(press(page, "Mod-Alt-m")).toBe(false);
    caretAt(page, [0, 0], [0, 5]);
    expect(press(page, "Mod-Alt-m")).toBe(true);
    expect(written.map(({ quote }) => quote)).toEqual(["hello"]);
  });

  it("is all that somebody is offered who may comment and not change the page", async () => {
    const { page, words: asked } = await open(["hello"]);
    act(() => page.editor.setEditable(false));
    caretAt(page, [0, 0], [0, 5]);
    expect(screen.getByRole("toolbar", { name: "Marked text" })).toBeInTheDocument();
    expect(bar().getAllByRole("button")).toHaveLength(1);
    await comment();
    expect(asked().quote).toBe("hello");
  });

  it("is not offered to somebody who may only read, or who may not comment", async () => {
    const { page, tell } = await open(["hello"], { mayWrite: false });
    caretAt(page, [0, 0], [0, 5]);
    expect(bar().queryByRole("button", { name: "Comment" })).toBeNull();
    expect(press(page, "Mod-Alt-m")).toBe(false);
    act(() => page.editor.setEditable(false));
    expect(screen.queryByRole("toolbar")).toBeNull();
    tell({ mayWrite: true });
    expect(bar().getByRole("button", { name: "Comment" })).toBeInTheDocument();
  });
});

describe("words with a comment on them", () => {
  it("stand out while their thread is open, and most while it is read: not by colour alone", async () => {
    const { page, tell } = await open(["hello wide world"], { lookOf: looking({}) });
    mark(page, first, 7, 11);
    expect(highlights(first)).toEqual([]);
    tell({ lookOf: looking({ [first]: "open" }) });
    expect(highlights(first)).toEqual(["wide"]);
    expect(words(first)).toHaveAttribute("role", "mark");
    expect(words(first)).not.toHaveAttribute("data-read");
    tell({ lookOf: looking({ [first]: "read" }) });
    expect(words(first)).toHaveAttribute("data-read");
    tell({ lookOf: looking({}) });
    expect(highlights(first)).toEqual([]);
  });

  it("have one highlight for each thread, and none for a mark that is nobody's here", async () => {
    const foreign = testId("ThreadId", 9);
    const { page } = await open(["hello wide world"], {
      lookOf: looking({ [first]: "open", [second]: "open" }),
    });
    mark(page, first, 1, 11);
    mark(page, second, 7, 17);
    mark(page, foreign, 1, 17);
    expect(highlights(first).join("")).toBe("hello wide");
    expect(highlights(second).join("")).toBe("wide world");
    expect(highlights(foreign)).toEqual([]);
    const all = [...document.querySelectorAll(".commented")];
    expect(all.every((one) => one.matches(`[data-of="${first}"], [data-of="${second}"]`))).toBe(
      true,
    );
  });

  it("keep their highlight when their block is moved, and as they are typed in", async () => {
    const { page } = await open(["hello wide world", "below"]);
    mark(page, first, 7, 11);
    caretAt(page, [0, 8]);
    typeText(page, "-");
    expect(highlights(first).join("")).toBe("wi-de");
    press(page, "Mod-Shift-ArrowDown");
    expect(shown(page)).toEqual(["below", "hello wi-de world"]);
    expect(highlights(first).join("")).toBe("wi-de");
  });

  it("lose their highlight with their letters", async () => {
    const { page } = await open(["hello wide world"]);
    mark(page, first, 7, 11);
    act(() => void page.editor.commands.deleteRange({ from: 7, to: 11 }));
    expect(highlights(first)).toEqual([]);
  });

  it("open their thread with the key, and each of several in turn", async () => {
    const { page, comments, tell } = await open(["hello wide world"]);
    mark(page, first, 7, 11);
    mark(page, second, 9, 17);
    caretAt(page, [0, 9]);
    press(page, "Mod-Alt-m");
    expect(comments.open).toHaveBeenLastCalledWith(first, "key");
    tell({ lookOf: looking({ [first]: "read", [second]: "open" }) });
    press(page, "Mod-Alt-m");
    expect(comments.open).toHaveBeenLastCalledWith(second, "key");
    tell({ lookOf: looking({ [first]: "open", [second]: "read" }) });
    press(page, "Mod-Alt-m");
    expect(comments.open).toHaveBeenLastCalledWith(first, "key");
  });

  it("open it with a press, but for a press that is for a link, and not once it is resolved", async () => {
    const { page, comments, tell } = await open(["hello wide world"]);
    mark(page, first, 7, 11);
    const pressed = (init: MouseEventInit = {}) => {
      act(() => {
        words(first)?.dispatchEvent(new MouseEvent("click", { bubbles: true, ...init }));
      });
    };
    pressed({ ctrlKey: true });
    expect(comments.open).not.toHaveBeenCalled();
    pressed();
    expect(comments.open).toHaveBeenLastCalledWith(first, "press");
    // To mark some of the text ends with a click too, and is about something else.
    caretAt(page, [0, 6], [0, 9]);
    pressed();
    caretAt(page, [0, 0]);
    tell({ lookOf: looking({}) });
    act(() => {
      page.editor.view.dom
        .querySelector("[data-thread-id]")
        ?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    expect(comments.open).toHaveBeenCalledTimes(1);
  });

  it("are gone to from the thread: the caret stands behind them, and a toggle that hides them opens", async () => {
    const { page, text } = await open(["toggle:more", ">hidden words"]);
    const from = page.editor.state.doc.child(0).nodeSize + 1;
    mark(page, first, from, from + 6);
    caretAt(page, [0, 0]);
    run(page, flipToggle(0));
    expect(closedToggles(page.editor.state).size).toBe(1);
    let isThere = false;
    act(() => {
      isThere = text().show(first);
    });
    expect(isThere).toBe(true);
    expect(closedToggles(page.editor.state).size).toBe(0);
    expect(caret(page)).toEqual([1, 6]);
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(text().show(second)).toBe(false);
  });

  it("get the focus themselves for somebody who may only read", async () => {
    const { page, text } = await open(["hello wide world"]);
    mark(page, first, 7, 11);
    act(() => page.editor.setEditable(false));
    act(() => void text().show(first));
    expect(words(first)).toHaveFocus();
  });
});

it("writes nothing into the page by itself", async () => {
  const { page, tell } = await open(["hello wide world"]);
  mark(page, first, 7, 11);
  const before = bodyOf(page.doc).toJSON();
  tell({ lookOf: looking({ [first]: "read" }), doing: { is: "reading", thread: first } });
  tell({ lookOf: looking({}), doing: { is: "nothing" } });
  expect(bodyOf(page.doc).toJSON()).toBe(before);
});

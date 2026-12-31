import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import type { ThreadId } from "@/api/types";
import { testId } from "@/test/ids";

import { bodyOf } from "../../collab/body";
import { closedToggles, flipToggle } from "../../flat/outlinePlugin";
import {
  caret,
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  run,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import type { CommentedText, MarkedWords, ShownThreads, TextComments, WordsLook } from "./talk";
import { threadsOn } from "./words";

closePagesAfterEach();

const first = testId("ThreadId", 1);
const second = testId("ThreadId", 2);

/** The comments beside a text: what they were asked, and what they say of the threads. */
function talk(begins: Partial<ShownThreads> = {}) {
  const listeners = new Set<() => void>();
  let shown: ShownThreads = {
    mayWrite: true,
    lookOf: () => "open",
    doing: { is: "nothing" },
    ...begins,
  };
  const texts: CommentedText[] = [];
  const tell = (changes: Partial<ShownThreads>) => {
    shown = { ...shown, ...changes };
    act(() => listeners.forEach((listener) => listener()));
  };
  const written: MarkedWords[] = [];
  const comments: TextComments = {
    shown: () => shown,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    write: (words) => written.push(words),
    open: vi.fn(),
    attach: (text) => {
      texts.push(text);
      return () => texts.splice(texts.indexOf(text), 1);
    },
  };
  const text = () => {
    const [found] = texts;
    if (found === undefined) throw new Error("The text is not there");
    return found;
  };
  const words = () => {
    const last = written.at(-1);
    if (last === undefined) throw new Error("Nobody wants to comment");
    return last;
  };
  return { comments, tell, text, words, written, listeners };
}

/** A page with comments beside it, once what draws them has come, as it does a moment after the page. */
async function open(lines: readonly string[], begins?: Partial<ShownThreads>) {
  const beside = talk(begins);
  const page = openPage(lines, { ui: [{ comments: beside.comments }] });
  await arrived();
  return { page, ...beside };
}

const arrived = () =>
  act(async () => {
    await Promise.resolve();
  });

/** How the words of the threads look: those that are not named are like any others. */
const looking =
  (looks: Readonly<Partial<Record<ThreadId, WordsLook>>>): ShownThreads["lookOf"] =>
  (thread) =>
    looks[thread] ?? "quiet";

/** Puts the mark of a thread on letters of a line, as the server does. */
function mark({ editor }: OpenPage, thread: ThreadId, from: number, to: number): void {
  const type = editor.schema.marks["comment"];
  if (type === undefined) throw new Error("There is no mark for comments");
  act(() => {
    editor.view.dispatch(editor.state.tr.addMark(from, to, type.create({ threadId: thread })));
    // What comes from the server is drawn from the start. This was written here, which nobody does.
    editor.view.dispatch(editor.state.tr.setMeta("comments", true));
  });
}

/** Every highlight of a thread, as its letters. */
const highlights = (thread: ThreadId) =>
  [...document.querySelectorAll(`[data-of="${thread}"]`)].map((one) => one.textContent);
const words = (thread: ThreadId) => document.querySelector<HTMLElement>(`[data-of="${thread}"]`);
const bar = () => within(screen.getByRole("toolbar"));
const comment = () => userEvent.click(bar().getByRole("button", { name: "Comment" }));

/** The letters between two places that were made for the server, as anybody else's document has them. */
function lettersBetween({ doc }: OpenPage, start: string, end: string): string {
  const at = (hex: string) => {
    const bytes = Uint8Array.from(hex.match(/../g) ?? [], (two) => Number.parseInt(two, 16));
    return Y.createAbsolutePositionFromRelativePosition(Y.decodeRelativePosition(bytes), doc);
  };
  const [from, to] = [at(start), at(end)];
  if (!(from?.type instanceof Y.XmlText) || to?.type !== from.type) return "not one text";
  const letters: string[] = [];
  for (let item = from.type._start; item !== null; item = item.right) {
    if (!item.deleted && item.content instanceof Y.ContentString) letters.push(item.content.str);
  }
  return letters.join("").slice(from.index, to.index);
}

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

  it("has no place once its words are gone", async () => {
    const { page, words: asked, text } = await open(["hello wide world"]);
    caretAt(page, [0, 6], [0, 10]);
    await comment();
    act(() => void page.editor.commands.deleteRange({ from: 7, to: 11 }));
    expect(text().placesOf(asked())).toBeNull();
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

describe("two people on one page", () => {
  async function pair(lines: readonly string[]) {
    const beside = talk();
    const both = openPair(lines, [{ comments: beside.comments }]);
    await arrived();
    return { ...both, ...beside };
  }
  /** The letters of a page that have the mark of a thread. */
  const marked = ({ editor }: OpenPage, thread: ThreadId): string => {
    const found: string[] = [];
    editor.state.doc.descendants((node) => {
      if (threadsOn(node).includes(thread)) found.push(node.text ?? "");
    });
    return found.join("");
  };

  it("lose neither comment when both arrive on the same words at once", async () => {
    const { a, b, sync } = await pair(["hello wide world"]);
    mark(a, first, 1, 11);
    mark(b, second, 7, 17);
    sync();
    for (const page of [a, b]) {
      expect(marked(page, first)).toBe("hello wide");
      expect(marked(page, second)).toBe("wide world");
    }
    expect(shown(a)).toEqual(shown(b));
  });

  it("keep the comment on its words while the other one types in them and around them", async () => {
    const { a, b, sync } = await pair(["hello wide world"]);
    mark(a, first, 7, 11);
    caretAt(b, [0, 0]);
    typeText(b, "Oh, ");
    caretAt(b, [0, 12]);
    typeText(b, "-");
    sync();
    expect(shown(a)).toEqual(["Oh, hello wi-de world"]);
    expect(marked(a, first)).toBe("wi-de");
    expect(marked(a, first)).toBe(marked(b, first));
  });

  it("have a comment on the words as they are by then, whatever the other one has done", async () => {
    const { a, b, sync, words: asked, text } = await pair(["one", "hello wide world"]);
    caretAt(a, [1, 6], [1, 10]);
    act(() => void press(a, "Mod-Alt-m"));
    expect(asked().quote).toBe("wide");
    caretAt(b, [1, 0]);
    typeText(b, "Oh, ");
    caretAt(b, [0, 3]);
    press(b, "Enter");
    sync();
    const between = text().placesOf(asked());
    expect(lettersBetween(a, between?.start ?? "", between?.end ?? "")).toBe("wide");
    // And the other one, who has the same letters, finds them at the same places.
    expect(lettersBetween(b, between?.start ?? "", between?.end ?? "")).toBe("wide");
  });
});

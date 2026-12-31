import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { ThreadId } from "@/api/types";

import {
  caretAt,
  closePagesAfterEach,
  openPair,
  press,
  shown,
  typeText,
  type OpenPage,
} from "../testing";

import { threadsOn } from "./words";

import { first, second, talk, open, arrived, mark, highlights, lettersBetween } from "./testing";

closePagesAfterEach();

describe("two people on one page", () => {
  /** The mark, as one page has it before the other: `sync` brings it there. */
  const markOne = ({ editor }: OpenPage, thread: ThreadId, from: number, to: number) => {
    const type = editor.schema.marks["comment"];
    act(() => {
      if (type === undefined) throw new Error("There is no mark for comments");
      editor.view.dispatch(editor.state.tr.addMark(from, to, type.create({ threadId: thread })));
    });
  };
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
    markOne(a, first, 1, 11);
    markOne(b, second, 7, 17);
    sync();
    for (const page of [a, b]) {
      expect(marked(page, first)).toBe("hello wide");
      expect(marked(page, second)).toBe("wide world");
    }
    expect(shown(a)).toEqual(shown(b));
  });

  it("keep the comment on its words while the other one types in them and around them", async () => {
    const { a, b, sync } = await pair(["hello wide world"]);
    markOne(a, first, 7, 11);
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

/** Which letters of which line each thread is drawn on, whatever pieces the drawing is made of. */
function drawn({ editor }: OpenPage): string[] {
  return [...editor.view.dom.querySelectorAll("[data-block]")].flatMap((block, line) => {
    const letters = new Map<string, string>();
    const walk = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
    for (let text = walk.nextNode(); text !== null; text = walk.nextNode()) {
      for (const thread of [first, second]) {
        const isOn = text.parentElement?.closest(`[data-of="${thread}"]`) ?? null;
        const said = text.textContent ?? "";
        letters.set(
          thread,
          (letters.get(thread) ?? "") + (isOn === null ? "·".repeat(said.length) : said),
        );
      }
    }
    return [...letters].map(([thread, said]) => `${line} ${thread.slice(-1)} ${said}`);
  });
}

describe("what is drawn while somebody writes", () => {
  it("stays on every letter of words with a bold one among them, and of a line that is split in them", async () => {
    const { page } = await open(["one two three four"]);
    mark(page, first, 1, 19);
    caretAt(page, [0, 4], [0, 7]);
    press(page, "Mod-b");
    expect(highlights(first).join("")).toBe("one two three four");
    caretAt(page, [0, 5]);
    typeText(page, "-");
    expect(highlights(first).join("")).toBe("one t-wo three four");
    caretAt(page, [0, 9]);
    press(page, "Enter");
    expect(highlights(first).join("")).toBe(shown(page).join(""));
  });

  /** A generator of numbers that is the same each time, by its seed. */
  const numbers = (seed: number) => {
    let state = seed;
    return (below: number): number => {
      state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
      return Math.floor((state / 2 ** 32) * below);
    };
  };

  it.each(Array.from({ length: 24 }, (_, seed) => seed + 1))(
    "is what it would be if it were drawn anew, after any edits (%i)",
    async (seed) => {
      const { page, tell } = await open(["one two three four", ">five six seven", "eight nine"]);
      const next = numbers(seed);
      mark(page, first, 2, 14);
      mark(page, second, 6, 30);
      const keys = ["Enter", "Backspace", "Delete", "Mod-b", "Mod-i", "Mod-e", "Tab"];
      const moves = ["Mod-Shift-ArrowDown", "Mod-Shift-ArrowUp", "Mod-z", "Mod-Shift-z"];
      for (let step = 0; step < 25; step += 1) {
        const lines = shown(page);
        const line = next(lines.length);
        const length = page.editor.state.doc.child(line).content.size;
        const [from, to] = [next(length + 1), next(length + 1)].sort((a, b) => a - b);
        caretAt(page, [line, from ?? 0], [line, next(3) === 0 ? (to ?? 0) : (from ?? 0)]);
        const all = [...keys, ...moves];
        const key = all[next(all.length * 2)];
        if (key === undefined) typeText(page, "x");
        else press(page, key);
        const followed = drawn(page);
        tell({});
        expect(followed).toEqual(drawn(page));
      }
    },
  );
});

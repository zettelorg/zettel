import { act } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import { vi } from "vitest";

import { parseText } from "@/api/boundary";
import type { Block } from "@/api/types";

import { focusText } from "../../focusText";
import type { PageDirectory } from "../pages/directory";
import { type OpenPage, openPage } from "../testing";
import * as helpParts from "./helpParts";
import type { HelpStanding, HelpText, Suggestion, TextHelp, Wish } from "./talk";

/** Somebody who helps, and says what the test has them say. */
export function fakeHelp(begin: HelpStanding = { is: "ready" }) {
  let standing = begin;
  const listeners = new Set<() => void>();
  const asked: { wish: Wish; text: HelpText; hear: (now: Suggestion) => void }[] = [];
  const [stop, leave] = [vi.fn(), vi.fn()];
  const become = (next: HelpStanding) =>
    act(() => {
      standing = next;
      for (const listener of [...listeners]) listener();
    });
  const help: TextHelp = {
    standing: () => standing,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    want: vi.fn(),
    agree: () => {
      become({ is: "ready" });
      return Promise.resolve(null);
    },
    ask: (wish, text, hear) => {
      asked.push({ wish, text, hear });
      return { stop, leave };
    },
  };
  const say = (now: Suggestion) =>
    act(() => {
      asked.at(-1)?.hear(now);
    });
  return { help, asked, stop, leave, become, say };
}

export const paragraph = (text: string, id: string | null = null): Block => ({
  id: id === null ? null : parseText("BlockId", id),
  indent: 0,
  content: { type: "paragraph", text: [{ type: "text", text, marks: [] }] },
});

/** A page with help beside its text, and what draws it here at once. */
export const helpedPage = (
  lines: readonly string[],
  help: TextHelp,
  pages: PageDirectory | null = null,
): OpenPage =>
  openPage(lines, { ui: [{ help, pages, loadHelp: () => Promise.resolve(helpParts) }] });

/** Marks what stands between two places that are found by their words. */
export function markWords({ editor }: OpenPage, first: string, last = first): void {
  const at = (words: string): number => {
    const found: number[] = [];
    editor.state.doc.descendants((node, pos) => {
      const index = node.isText ? (node.text ?? "").indexOf(words) : -1;
      if (index !== -1) found.push(pos + index);
    });
    const [place] = found;
    if (place === undefined) throw new Error(`"${words}" is not on the page`);
    return place;
  };
  const selection = TextSelection.create(editor.state.doc, at(first), at(last) + last.length);
  act(() => {
    focusText(editor);
    editor.view.dispatch(editor.state.tr.setSelection(selection));
  });
}

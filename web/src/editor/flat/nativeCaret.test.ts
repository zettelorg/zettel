import { NodeSelection, Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { afterEach, expect, it, vi } from "vitest";

import { type Client, select } from "../fuzz/client";
import { closeClients, closeClientsAfterEach, openBlocks, outline } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const key = new PluginKey<DecorationSet>("drawn");

/** Something on the page that is no text, like the caret of somebody else. */
const drawn = () =>
  new Plugin({
    key,
    state: {
      init: () => DecorationSet.empty,
      apply: (tr, old) =>
        tr.getMeta(key) === undefined
          ? old.map(tr.mapping, tr.doc)
          : DecorationSet.create(tr.doc, [Decoration.widget(2, () => document.createElement("i"))]),
    },
    props: { decorations: (state) => key.getState(state) },
  });

let page: HTMLElement | null = null;
afterEach(() => {
  page?.remove();
  page = null;
});

/** Somebody with the caret in the second line, of which the browser has moved it to the start. */
function movedByBrowser(): Client {
  const client = openBlocks([block("x", "one"), block("y", "two words")]);
  const { editor } = client;
  editor.registerPlugin(drawn());
  page = editor.view.dom;
  document.body.append(page);
  editor.view.focus();
  select(client, 1, 5);
  const words = Array.from(page.querySelectorAll("*")).findLast(
    ({ textContent }) => textContent === "two words",
  );
  // ProseMirror hears of it a moment later.
  document.getSelection()?.collapse(words?.firstChild ?? null, 0);
  return client;
}

const type = ({ editor: { view } }: Client) => view.dispatch(view.state.tr.insertText("Z"));

it("a letter lands where a key has put the caret, although something was drawn right after it", () => {
  const client = movedByBrowser();
  const { view } = client.editor;
  view.dispatch(view.state.tr.setMeta(key, true));
  type(client);
  expect(outline(client)).toBe("one | Ztwo words");
});

it("a letter is bold where a key has put the caret, when bold was chosen right after it", () => {
  const client = movedByBrowser();
  client.editor.commands.toggleMark("bold");
  type(client);
  expect(outline(client)).toBe("one | Ztwo words");
  expect(client.editor.getHTML()).toContain("<strong>Z</strong>");
});

it("nothing asks the browser for the caret while a word is composed", () => {
  const client = movedByBrowser();
  const { view } = client.editor;
  view.dom.dispatchEvent(new CompositionEvent("compositionstart"));
  expect(view.composing).toBe(true);
  const before = view.state.selection.from;
  view.dispatch(view.state.tr.setMeta(key, true));
  expect(view.state.selection.from).toBe(before);
});

it("leaves no listener on the document once the page is closed, also when a whole block was selected", () => {
  const listening = new Set<unknown>();
  const [add, remove] = [
    vi.spyOn(document, "addEventListener"),
    vi.spyOn(document, "removeEventListener"),
  ];
  add.mockImplementation((_type: string, listener: unknown) => void listening.add(listener));
  remove.mockImplementation((_type: string, listener: unknown) => void listening.delete(listener));
  const { editor } = openBlocks([block("x", "one"), block("y", "two words")]);
  editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 0)));
  expect(listening.size).toBeGreaterThan(0);
  closeClients();
  expect([...listening]).toEqual([]);
  add.mockRestore();
  remove.mockRestore();
});

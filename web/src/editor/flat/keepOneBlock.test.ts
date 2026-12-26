import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { run, select } from "../fuzz/client";
import { closeClientsAfterEach, openClient, outline, Pair, runAt } from "../fuzz/pair";
import { block, seedPage } from "../fuzz/seed";
import { deleteBlocks } from "./moving";

closeClientsAfterEach();

describe("a page without a block", () => {
  it("is reached when each deletes one of the last two, and stays editable for both", () => {
    const pair = new Pair([block("x", "one"), block("y", "two")]);
    runAt(pair.a, 0, 0, deleteBlocks);
    runAt(pair.b, 1, 0, deleteBlocks);
    pair.sync();
    expect(pair.a.editor.state.doc.childCount).toBe(0);
    for (const { contentErrors, editor } of [pair.a, pair.b]) {
      expect(contentErrors).toEqual([]);
      expect(editor.view.editable).toBe(true);
    }
  });

  it("gets one from whoever types, and nothing is written before", () => {
    const client = openClient(seedPage([]));
    expect(Y.encodeStateVector(client.doc)).toEqual(Uint8Array.of(0));
    const { view } = client.editor;
    const insert = () => view.state.tr.insertText("no");
    const handled = view.someProp("handleTextInput", (handle) => handle(view, 0, 0, "ab", insert));
    expect(handled).toBe(true);
    expect(outline(client)).toBe("ab");
    expect(client.editor.state.selection.head).toBe(3);
  });

  /** A key on a page that somebody has written on and then undone everything. */
  function undoneThenKey(...keys: KeyboardEventInit[]) {
    const client = openClient(seedPage([]));
    const { view, commands } = client.editor;
    view.someProp("handleTextInput", (handle) => handle(view, 0, 0, "ab", () => view.state.tr));
    commands.undo();
    expect(client.editor.state.doc.childCount).toBe(0);
    for (const key of keys) {
      const event = new KeyboardEvent("keydown", key);
      view.someProp("handleKeyDown", (handle) => handle(view, event));
    }
    return client;
  }

  it("gets none from a key that does not write", () => {
    const keys = ["Escape", "Shift", "ArrowDown", "Home", "Backspace", "F5"];
    const client = undoneThenKey(...keys.map((key) => ({ key })), { key: "c", ctrlKey: true });
    expect(client.editor.state.doc.childCount).toBe(0);
  });

  it("can be redone after everything was undone, by key and after a click", () => {
    const byKey = undoneThenKey({ key: "z", ctrlKey: true, shiftKey: true });
    expect(outline(byKey)).toBe("ab");
    const client = undoneThenKey();
    const { view } = client.editor;
    const click = new MouseEvent("click");
    view.someProp("handleClick", (handle) => handle(view, 0, click));
    expect(client.editor.state.doc.childCount).toBe(1);
    client.editor.commands.redo();
    expect(outline(client)).toBe("ab");
  });

  it("loses no empty line of others in an undo after a click", () => {
    const pair = new Pair([block("x", "one"), block("y", ""), block("z", "two")]);
    select(pair.b, 0, 0);
    pair.b.editor.view.dispatch(pair.b.editor.state.tr.insertText("!"));
    pair.sync();
    // The binding writes the page after a click too, and there is nothing new on it.
    select(pair.a, 2, 0);
    pair.a.editor.view.dispatch(pair.a.editor.state.tr.insertText("?"));
    pair.a.editor.commands.undo();
    expect(pair.merged()).toBe("!one |  | two");
  });

  it("gets one from an input method, which writes where the caret is", () => {
    const client = undoneThenKey({ key: "Process" });
    expect(client.editor.state.doc.childCount).toBe(1);
  });

  it("does not come from deleting the last block oneself", () => {
    const client = openClient(seedPage([block("x", "one")]));
    select(client, 0, 0);
    run(client, deleteBlocks);
    expect(client.editor.state.doc.childCount).toBe(1);
  });
});

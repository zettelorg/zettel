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

  it("does not come from deleting the last block oneself", () => {
    const client = openClient(seedPage([block("x", "one")]));
    select(client, 0, 0);
    run(client, deleteBlocks);
    expect(client.editor.state.doc.childCount).toBe(1);
  });
});

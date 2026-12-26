import { TextSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";

import { duplicateBlocks } from "../flat/moving";
import { turnInto } from "../flat/turnInto";
import { type ClientOptions, pasteText, run } from "../fuzz/client";
import { LoopError } from "../fuzz/limits";
import { closeClientsAfterEach, openBlocks, outline } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { createRandomId } from "./ids";

closeClientsAfterEach();

it("makes ids of 12 letters and digits", () => {
  const ids = Array.from({ length: 200 }, createRandomId);
  expect(ids.every((id) => /^[0-9a-z]{12}$/.test(id))).toBe(true);
  expect(new Set(ids).size).toBe(200);
});

const idsOf = (client: ReturnType<typeof openBlocks>) =>
  client.editor.state.doc.children.map(({ attrs }): unknown => attrs["id"]);

it("names new blocks and copies, and leaves the others alone", () => {
  const client = openBlocks([block("x", "one"), block("y", "two")]);
  run(client, duplicateBlocks);
  client.editor.commands.insertContentAt(0, client.editor.getJSON().content[0] ?? []);
  const ids = idsOf(client);
  expect(ids).toHaveLength(4);
  expect(new Set(ids).size).toBe(4);
  expect(ids).toEqual(expect.arrayContaining(["x", "y"]));
});

it("names many new blocks in one step, and leaves the caret where it is", () => {
  const client = openBlocks([block("x", "one")]);
  const { editor } = client;
  let steps = 0;
  editor.on("transaction", ({ transaction, appendedTransactions }) => {
    for (const one of [transaction, ...appendedTransactions]) steps += one.steps.length;
  });
  pasteText(client, Array.from({ length: 200 }, (_, index) => `line ${index}`).join("\n\n"));
  const ids = idsOf(client);
  expect(ids.length).toBeGreaterThanOrEqual(200);
  expect(new Set(ids).size).toBe(ids.length);
  expect(steps).toBeLessThan(5);
  editor.view.dispatch(editor.state.tr.insertText("!"));
  expect(outline(client)).toMatch(/line 199!/);
});

describe("a change to a fully selected page of empty blocks", () => {
  function changeAll(without: ClientOptions["without"] = []) {
    const client = openBlocks([block("x", ""), block("y", "")], { without });
    const { view } = client.editor;
    view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, 1, 3)));
    run(client, turnInto({ kind: "quote" }));
    return client;
  }

  it("never ends when Tiptap's keymap extension meets these ids, for a lone user too", () => {
    expect(() => changeAll(["keymapOff"])).toThrow(LoopError);
  });

  it("just happens when that extension is off", () => {
    expect(outline(changeAll())).toBe("quote: | quote:");
  });
});

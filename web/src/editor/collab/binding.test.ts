import { Editor } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { expect, it } from "vitest";
import * as Y from "yjs";

import { block, seedPage } from "../fuzz/seed";
import { aroundWrites } from "./binding";
import { openBody, pageBodyOptions } from "./body";

it("goes around each write once, however often plugins are added", () => {
  const doc = new Y.Doc();
  Y.applyUpdate(doc, seedPage([block("x", "text")]));
  let writes = 0;
  const counted = aroundWrites("counted", (write) => {
    writes++;
    write();
  });
  const editor = new Editor({
    ...pageBodyOptions,
    element: document.createElement("div"),
    extensions: [...openBody(doc).extensions, counted],
  });
  for (let menu = 0; menu < 5; menu++) editor.registerPlugin(new Plugin({}));
  writes = 0;
  editor.view.dispatch(editor.state.tr.insertText("!", 1));
  expect(writes).toBe(1);
  editor.destroy();
});

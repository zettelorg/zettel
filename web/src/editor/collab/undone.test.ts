import { expect, it } from "vitest";
import * as Y from "yjs";

import { bodyOf } from "./body";
import { nothing } from "./edits";
import { setAttributes } from "./inlinePieces";
import { uselessBlocks } from "./undone";

it("no block with text in it is useless", () => {
  const doc = new Y.Doc();
  const body = bodyOf(doc);
  const lines = ["", "abc"].map((text) => {
    const line = new Y.XmlElement("textBlock");
    line.insert(0, [new Y.XmlText(text)]);
    return line;
  });
  let useless: Y.XmlElement[] = [];
  doc.once("beforeObserverCalls", (transaction) => {
    useless = uselessBlocks({ transaction, takes: nothing(), brings: nothing() }, body);
  });
  doc.transact(() => {
    body.insert(0, lines);
    for (const [index, line] of lines.entries()) setAttributes(line, { id: `b${index}` });
  });
  expect(useless).toEqual(lines.slice(0, 1));
});

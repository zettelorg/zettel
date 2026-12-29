// What a browser writes in one go, and what its person types elsewhere in the same update.
import * as Y from "yjs";
import { Client, canonical } from "./client.mjs";
import { schema } from "./schema.mjs";

/**
 * Ana's page puts back "hello big world", of which "big" was bold, as it does: one string behind the
 * other, each with its marks. Then she types "!" directly behind it, "x" into its first word, and
 * "new" in the other block. `written` is each string of that as her browser sends it, in the order
 * of the clocks, and whether it goes on where the one before it ends. It is there twice: as the updates
 * of her edits put together, and as her document writes all of them out. Then she writes "ab" and "cd"
 * with thirty-two marks on it, and once more with thirty-three.
 */
export function written() {
  const ana = new Client(12);
  const blocks = ["first", "second"].map((id) =>
    schema.node("textBlock", { id }, schema.text(`Seen in ${id}`)),
  );
  ana.edit((tr) => tr.insert(0, blocks));
  const base = ana.take();
  const before = Y.encodeStateVector(ana.doc);
  const textOf = (id) =>
    ana.root
      .toArray()
      .find((block) => block.getAttribute("id") === id)
      .get(0);
  const first = textOf("first");
  ana.doc.transact(() => {
    let at = 0;
    for (const [letters, marks] of [
      ["hello ", {}],
      ["big", { bold: {} }],
      [" world", {}],
    ]) {
      first.insert(at, letters, { ...marks });
      at += letters.length;
    }
  });
  first.insert(15, "!", {});
  first.insert(2, "x", {});
  textOf("second").insert(0, "new", {});
  const BEHIND = "behind";
  const APART = "apart";
  const strings = (name, bytes, expected) => {
    const { structs } = Y.decodeUpdate(bytes);
    const letters = structs.filter(({ content }) => content instanceof Y.ContentString);
    const found = letters.map(({ content }) => content.str);
    if (canonical(found) !== canonical(expected.map(([text]) => text))) {
      throw new Error(`${name} has ${JSON.stringify(found)}`);
    }
    return [
      [name, bytes],
      ...expected.map(([text, stands]) => [`${name}-string`, `${stands}:${text}`]),
    ];
  };
  const records = [
    ...base.map((bytes) => ["update", bytes]),
    ...strings("put-together", Y.mergeUpdates(ana.take()), [
      ["hello ", APART],
      ["big", BEHIND],
      [" world", BEHIND],
      ["!", BEHIND],
      ["x", APART],
      ["new", APART],
    ]),
    ...strings("written-out", Y.encodeStateAsUpdate(ana.doc, before), [
      ["he", APART],
      ["llo ", BEHIND],
      ["big", BEHIND],
      [" world!", BEHIND],
      ["x", APART],
      ["new", APART],
    ]),
  ];
  // A string behind so many marks, written as an editor writes text that has them. Each is an edit of its
  // own, in a block of its own.
  const marked = (id, many) => {
    const marks = Object.fromEntries(Array.from({ length: many }, (_, at) => [`m${at}`, true]));
    ana.doc.transact(() => {
      textOf(id).insert(0, "ab", {});
      textOf(id).insert(2, "cd", marks);
    });
    const bytes = Y.mergeUpdates(ana.take());
    const formats = Y.decodeUpdate(bytes).structs.filter(
      ({ content }) => content instanceof Y.ContentFormat,
    );
    if (formats.length !== 2 * many) {
      throw new Error(`${formats.length} marks for ${many}`);
    }
    return bytes;
  };
  return [...records, ["few-marks", marked("second", 32)], ["many-marks", marked("first", 33)]];
}

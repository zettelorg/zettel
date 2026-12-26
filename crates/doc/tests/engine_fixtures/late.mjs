// Text that comes for a block which somebody has deleted.
import * as Y from "yjs";
import { Client } from "./client.mjs";
import { random } from "./edits.mjs";
import { schema } from "./schema.mjs";

const CASES = 60;
const ANA = 11;

/** Types a word somewhere in the first block, or deletes a few letters there. */
function change(r, ana, number) {
  const end = ana.content.child(0).content.size;
  const at = r.below(end + 1);
  if (number > 0 && r.chance(0.3)) {
    ana.edit((tr) => tr.delete(1 + at, 1 + Math.min(end, at + 1 + r.below(4))));
    return;
  }
  const word = `${r.pick(["ab", "øc", "🔥e"])}${number}`;
  const marks = r.chance(0.2) ? [schema.mark("bold")] : [];
  ana.edit((tr) => tr.insert(1 + at, schema.text(word, marks)));
}

/** At the end, and then at the start. */
function typeAtBothEnds(ana) {
  const end = ana.content.child(0).content.size;
  ana.edit((tr) => tr.insert(1 + end, schema.text(" world")));
  ana.edit((tr) => tr.insert(1, schema.text("hello ")));
}

/** What she typed next to each other, whatever became of it, is one place. */
function places(text) {
  const records = [];
  let isInPlace = false;
  for (let item = text._start; item; item = item.right) {
    const isHers = item.id.client === ANA;
    if (isHers && !isInPlace) records.push(["place", ""]);
    isInPlace = isHers;
    if (isHers && !item.deleted && item.content instanceof Y.ContentString) {
      records.push(["clock", String(item.id.clock)], ["letters", item.content.str]);
    }
  }
  return records;
}

function play(seed) {
  const r = random(seed);
  const author = new Client(1);
  const lines = ["first", "second"].map((id) =>
    schema.node("textBlock", { id }, schema.text(`seen in ${id}`)),
  );
  author.edit((tr) => tr.insert(0, lines));
  const base = author.take();
  const [ana, bob] = [ANA, 12].map((id) => new Client(id));
  for (const bytes of base) for (const reader of [ana, bob]) reader.receive(bytes);
  bob.edit((tr) => tr.delete(0, tr.doc.child(0).nodeSize));
  const text = ana.root.get(0).get(0);
  if (seed === 0) typeAtBothEnds(ana);
  else for (let number = 0; number < 2 + r.below(9); number++) change(r, ana, number);
  return [
    ["case", String(seed)],
    ...base.map((bytes) => ["update", bytes]),
    ...bob.take().map((bytes) => ["deletion", bytes]),
    ["late", Y.mergeUpdates(ana.take())],
    ...places(text),
  ];
}

/**
 * Ana types here and there in a block that somebody has deleted, corrects some of it, and hears of
 * the deletion only after that. All of it comes as one update. For every place where she typed, the
 * letters that are left are listed as Yjs shows them, with their clocks.
 */
export const late = () => Array.from({ length: CASES }, (_, seed) => play(seed)).flat();

// What a page writes when it puts a text back where the text beside it has a mark already.
import * as Y from "yjs";
import { Client, canonical } from "./client.mjs";
import { schema } from "./schema.mjs";

const [AUTHOR, MOVER, TYPIST] = [1, 100, 200];
const BEHIND = "behind";
const APART = "apart";

const marks = (names) => names.map((name) => schema.mark(name));
const textOf = (client, id) =>
  client.root
    .toArray()
    .find((block) => block.getAttribute("id") === id)
    .get(0);
const idOf = (id) => (id ? `${id.client}:${id.clock}` : "none");

/** The strings of an update, with what each has on its sides. */
const stringsOf = (bytes) =>
  Y.decodeUpdate(bytes).structs.filter(({ content }) => content instanceof Y.ContentString);

/** The clocks of these strings, those that follow each other as one range: "first:length". */
function clocksOf(strings) {
  const ranges = [];
  for (const { id, length } of strings.toSorted((a, b) => a.id.clock - b.id.clock)) {
    const last = ranges.at(-1);
    if (last && last[0] + last[1] === id.clock) last[1] += length;
    else ranges.push([id.clock, length]);
  }
  return ranges.map(([first, length]) => `${first}:${length}`);
}

/**
 * The page has "Call now" and "Dial two", of which "now" and "two" have the marks of `marked`, and
 * "three". Somebody moves the first block below the second, and `then` goes on there. Meanwhile the
 * typist types `typed` into that block where it was, at `at`: text with marks of its own. All of it
 * comes late, as one update. Then the page of the typist puts it `back` as it does: each run of text
 * with its marks, one behind the other. `between` says what the two strings have between them by then.
 * `typed` is recorded as it read, with the `clocks` that it had, and how the block `reads` in the end.
 */
function play({ name, marked, at, typed, then, back, between, expected }) {
  const author = new Client(AUTHOR);
  const line = (id, plain, other) =>
    schema.node("textBlock", { id }, [schema.text(plain), schema.text(other, marks(marked))]);
  author.edit((tr) =>
    tr.insert(0, [
      line("x", "Call ", "now"),
      line("y", "Dial ", "two"),
      schema.node("textBlock", { id: "z" }, schema.text("three")),
    ]),
  );
  const page = author.take();
  const [mover, typist] = [MOVER, TYPIST].map((id) => new Client(id));
  for (const bytes of page) for (const reader of [mover, typist]) reader.receive(bytes);

  mover.edit((tr) => {
    const block = tr.doc.child(0);
    tr.delete(0, block.nodeSize);
    tr.insert(tr.doc.child(0).nodeSize, block);
  });
  then?.(textOf(mover, "x"));
  const moves = mover.take();

  let offset = at;
  for (const [letters, names] of typed) {
    typist.edit((tr) => tr.insert(1 + offset, schema.text(letters, marks(names))));
    offset += letters.length;
  }
  const late = Y.mergeUpdates(typist.take());
  const clocks = clocksOf(stringsOf(late));
  if (clocks.length !== 1) throw new Error(`${name}: the page names ${clocks}`);

  for (const bytes of moves) typist.receive(bytes);
  typist.doc.transact(() => {
    for (const [block, to, letters, names] of back) {
      // As the editor does: a copy, because Yjs adds to the object.
      textOf(typist, block).insert(
        to,
        letters,
        Object.fromEntries(names.map((mark) => [mark, {}])),
      );
    }
  });
  const written = Y.mergeUpdates(typist.take());
  const strings = stringsOf(written);
  const found = strings.map(({ content }) => content.str);
  if (canonical(found) !== canonical(expected.map(([letters]) => letters))) {
    throw new Error(`${name} has ${JSON.stringify(found)}`);
  }
  const [first, second] = strings;
  const others = Y.decodeUpdate(written).structs.length - strings.length;
  const sides = `${idOf(first.rightOrigin)} ${idOf(second.origin)}`;
  const isOne = canonical(first.rightOrigin) === canonical(second.origin);
  const kind = { one: isOne, several: !isOne }[between];
  if (others !== 0 || second.origin.client === TYPIST || !kind) {
    throw new Error(`${name}: ${others} marks, and between the strings ${sides}`);
  }
  const reads = textOf(typist, "x").toDelta();
  return [
    ["case", name],
    ...page.map((bytes) => ["page", bytes]),
    ...moves.map((bytes) => ["move", bytes]),
    ["late", late],
    ["typed", typed.map(([letters]) => letters).join("")],
    ...clocks.map((range) => ["clocks", range]),
    ["back", written],
    ["reads", reads.map(({ insert }) => insert).join("")],
    ...expected.map(([letters, stands]) => ["string", `${stands}:${letters}`]),
  ];
}

const BOLD = ["bold"];
const BOTH = ["bold", "italic"];

/**
 * A text is put back in front of a bold word, behind one at the end of its block, in front of a word
 * with two marks, and where somebody has typed a bold word and deleted it since: Yjs writes no mark
 * where the text beside the place has it, and writes behind what is deleted there. The second string has
 * something on its left that is not of this update, and is no letter. Then two strings around a letter,
 * and two at the same place in two blocks: these are apart.
 */
export const besideMarks = () =>
  [
    {
      name: "in front of a bold word",
      marked: BOLD,
      at: 5,
      typed: [
        ["us ", []],
        ["right ", BOLD],
      ],
      back: [
        ["x", 5, "us ", []],
        ["x", 8, "right ", BOLD],
      ],
      between: "one",
      expected: [
        ["us ", APART],
        ["right ", BEHIND],
      ],
    },
    {
      name: "behind a bold word at the end",
      marked: BOLD,
      at: 8,
      typed: [
        [" thing", BOLD],
        [" and more", []],
      ],
      back: [
        ["x", 8, " thing", BOLD],
        ["x", 14, " and more", []],
      ],
      between: "one",
      expected: [
        [" thing", APART],
        [" and more", BEHIND],
      ],
    },
    {
      name: "in front of a word with two marks",
      marked: BOTH,
      at: 5,
      typed: [
        ["us ", []],
        ["right ", BOTH],
      ],
      back: [
        ["x", 5, "us ", []],
        ["x", 8, "right ", BOTH],
      ],
      between: "several",
      expected: [
        ["us ", APART],
        ["right ", BEHIND],
      ],
    },
    {
      name: "where a word was deleted",
      marked: BOLD,
      at: 5,
      typed: [
        ["us ", []],
        ["right ", BOLD],
      ],
      then: (text) => {
        text.insert(5, "old ", { bold: {} });
        text.delete(5, 4);
      },
      back: [
        ["x", 5, "us ", []],
        ["x", 8, "right ", BOLD],
      ],
      between: "several",
      expected: [
        ["us ", APART],
        ["right ", BEHIND],
      ],
    },
    {
      name: "around a letter",
      marked: BOLD,
      at: 5,
      typed: [["us right ", []]],
      back: [
        ["x", 2, "us ", []],
        ["x", 6, "right ", []],
      ],
      between: "one",
      expected: [
        ["us ", APART],
        ["right ", APART],
      ],
    },
    {
      name: "in two blocks",
      marked: BOLD,
      at: 5,
      typed: [
        ["us ", []],
        ["right ", BOLD],
      ],
      back: [
        ["x", 5, "us ", []],
        ["y", 5, "right ", BOLD],
      ],
      between: "several",
      expected: [
        ["us ", APART],
        ["right ", APART],
      ],
    },
  ].flatMap(play);

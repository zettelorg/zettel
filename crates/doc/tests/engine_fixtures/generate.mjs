// Records what real Yjs and y-tiptap write, for the tests in `../engine_*.rs`.
//
//     cd crates/doc/tests/engine_fixtures
//     pnpm install && pnpm generate
//
// The files are committed, so the tests need no Node. The same versions write the same bytes: run
// this again only to change what is recorded or to move to another version of Yjs or y-tiptap.
//
// A `.bin` file is a list of records, each a name and some bytes, both with their length in front
// (lib0 `writeVarString` and `writeVarUint8Array`). `support/fixtures.rs` reads it.
import { writeFileSync } from "node:fs";
import {
  absolutePositionToRelativePosition,
  initProseMirrorDoc,
  relativePositionToAbsolutePosition,
} from "@tiptap/y-tiptap";
import * as buffer from "lib0/buffer";
import * as encoding from "lib0/encoding";
import * as awareness from "y-protocols/awareness";
import * as sync from "y-protocols/sync";
import * as Y from "yjs";
import { Client, canonical, treeOf } from "./client.mjs";
import { block, everyBlock, random, randomEdit } from "./edits.mjs";
import { schema } from "./schema.mjs";

const encoded = (write) => {
  const encoder = encoding.createEncoder();
  write(encoder);
  return encoding.toUint8Array(encoder);
};

function save(file, records) {
  const bytes = encoded((encoder) => {
    for (const [name, value] of records) {
      encoding.writeVarString(encoder, name);
      const data = typeof value === "string" ? new TextEncoder().encode(value) : value;
      encoding.writeVarUint8Array(encoder, data);
    }
  });
  writeFileSync(new URL(`${file}.bin`, import.meta.url), bytes);
  console.log(`${file}.bin: ${records.length} records, ${bytes.length} bytes`);
}

const tree = (client) => ["tree", canonical(treeOf(client.root))];
const update = (bytes) => ["update", bytes];

/**
 * Editors behind a server that keeps a log. Each sees the log up to a point of its own, so their
 * edits are concurrent. Returns the log and an editor that has seen all of it.
 */
function session(seed, { clients, edits }) {
  const r = random(seed);
  const log = [];
  const editors = Array.from({ length: clients }, (_, i) => new Client(100 * seed + i));
  const seen = new Map(editors.map((editor) => [editor, 0]));
  const send = (editor) => {
    for (const bytes of editor.take()) log.push(bytes);
  };
  const catchUp = (editor, end = log.length) => {
    for (; seen.get(editor) < end; seen.set(editor, seen.get(editor) + 1)) {
      editor.receive(log[seen.get(editor)]);
    }
    send(editor);
  };

  for (let i = 0; i < edits; i++) {
    const editor = r.pick(editors);
    catchUp(editor, seen.get(editor) + r.below(log.length - seen.get(editor) + 1));
    editor.edit((tr) => randomEdit(r, tr));
    send(editor);
  }
  // Catching up can make Yjs clean up formatting, which the others have to see too.
  while (editors.some((editor) => seen.get(editor) < log.length)) {
    for (const editor of editors) catchUp(editor);
  }
  const contents = new Set(editors.map((editor) => canonical(treeOf(editor.root))));
  if (contents.size !== 1) throw new Error(`session ${seed} did not converge`);
  return { log, editor: editors[0] };
}

for (const [seed, clients] of [1, 2, 3, 4, 5, 6].entries()) {
  const { log, editor } = session(seed + 1, { clients: Math.min(clients, 4), edits: 90 });
  const state = ["state-vector", Y.encodeStateVector(editor.doc)];
  save(`session-${seed + 1}`, [...log.map(update), state, tree(editor)]);
}

/** One document with every node, mark and kind of attribute. */
{
  const client = new Client(7);
  client.edit((tr) => tr.insert(0, everyBlock(random(7))));
  const marks = [
    schema.mark("bold"),
    schema.mark("color", { text: "red" }),
    schema.mark("link", { href: 'https://example.org/?q="ü"' }),
    schema.mark("comment", { threadId: "one" }),
    schema.mark("comment", { threadId: "two" }),
  ];
  const text = marks.map((mark, i) => schema.text(`${i}🔥`, marks.slice(0, i + 1)));
  client.edit((tr) => tr.insert(0, schema.node("textBlock", { id: "marks" }, text)));
  save("every-node", [...client.take().map(update), tree(client)]);
}

/** Two texts in one block: what two editors without the empty text make of it. */
{
  const [a, b] = [new Client(1), new Client(2)];
  a.doc.transact(() => a.root.insert(0, [new Y.XmlElement("textBlock")]));
  b.receive(a.sent[0]);
  for (const [client, text] of [
    [a, "🔥one"],
    [b, "two"],
  ]) {
    client.root.get(0).insert(0, [new Y.XmlText(text)]);
  }
  b.take().forEach((bytes) => a.receive(bytes));
  save("two-texts", [update(Y.encodeStateAsUpdate(a.doc)), tree(a)]);
}

/** Names of overlapping marks: the attributes, then the name y-tiptap gives them. */
{
  const names = ["t1", "thread-2", "", "ünï 🔥", "x".repeat(200)].flatMap((threadId) => {
    const client = new Client(1);
    const text = schema.text("x", [schema.mark("comment", { threadId })]);
    client.edit((tr) => tr.insert(0, schema.node("textBlock", null, text)));
    const [{ attributes }] = client.root.get(0).get(0).toDelta();
    return [
      ["thread", threadId],
      ["name", Object.keys(attributes)[0]],
    ];
  });
  save("mark-names", names);
}

/** Numbers, and how lib0 stores each in an attribute. */
{
  const numbers = [0, 1, -1, 64, 2 ** 31 - 1, -(2 ** 31 - 1), -(2 ** 31), 2 ** 31, 2 ** 53 - 1];
  numbers.push(0.5, 62.5, 0.1, -1.75, 1e21, 5e-324, Number.MAX_VALUE);
  const records = numbers.flatMap((number) => [
    ["number", String(number)],
    ["encoded", buffer.encodeAny(number)],
  ]);
  save("numbers", records);
}

/** Selections as y-tiptap anchors them, and the text they cover, before and after more edits. */
{
  const client = new Client(1);
  const mention = schema.node("mention", { id: "m", userId: "u" });
  const paragraph = (...content) => schema.node("textBlock", null, content);
  client.edit((tr) =>
    tr.insert(0, [
      paragraph(schema.text("one 🔥 two")),
      schema.node("divider"),
      paragraph(schema.text("left "), mention, schema.text(" right")),
      paragraph(schema.text("last")),
    ]),
  );
  const { doc, mapping } = initProseMirrorDoc(client.root, schema);
  const anchor = (at) => absolutePositionToRelativePosition(at, client.root, mapping);
  const selections = [
    [5, 7],
    [1, 12],
    [8, 21],
    [16, 23],
    [1, doc.content.size - 1],
    [5, 5],
  ];
  const anchors = selections.map((ends) => ends.map(anchor));
  const covered = () => {
    const now = initProseMirrorDoc(client.root, schema);
    const place = (end) =>
      relativePositionToAbsolutePosition(client.doc, client.root, end, now.mapping);
    return anchors.map((ends) => now.doc.textBetween(...ends.map(place), "|", ""));
  };
  const before = covered();
  const made = client.take();
  client.edit((tr) => tr.insert(1, schema.text("🚀 zero ")));
  client.edit((tr) => tr.insert(0, block(random(3))));
  const after = covered();
  save("anchors", [
    ...made.map(update),
    ...client.take().map((bytes) => ["later", bytes]),
    ...anchors.flatMap(([start, end], i) => [
      ["start", Y.encodeRelativePosition(start)],
      ["end", Y.encodeRelativePosition(end)],
      ["text", before[i]],
      ["later-text", after[i]],
    ]),
  ]);
}

/** An update that deletes both text and a mark's end, after which Yjs tidies up and y-octo does not. */
{
  const first = new Client(1);
  const text = new Y.XmlText("xabc");
  first.doc.transact(() => {
    const element = new Y.XmlElement("textBlock");
    element.insert(0, [text]);
    first.root.insert(0, [element]);
  });
  text.format(3, 1, { italic: {} });
  const base = Y.encodeStateAsUpdate(first.doc);
  const [deletes, formats] = [new Client(2), new Client(3)];
  for (const client of [deletes, formats]) client.receive(base);
  const textOf = (client) => client.root.get(0).get(0);
  textOf(formats).format(2, 1, { bold: {} });
  textOf(deletes).delete(1, 3);
  const [bold] = formats.take();
  const [deletion] = deletes.take();
  formats.receive(deletion);
  const [tidied] = formats.take();
  save("cleanup", [
    update(base),
    update(bold),
    update(deletion),
    ["tidied", tidied],
    tree(formats),
  ]);
}

/**
 * Ana types into blocks while Bob, who has not seen that, deletes one, moves another down and
 * turns the third into code, which y-tiptap stores as a new element each time.
 */
{
  const [ana, carl] = [new Client(11), new Client(13)];
  const ids = ["first", "second", "third", "fourth", "fifth"];
  const blocks = ids.map((id) => schema.node("textBlock", { id }, schema.text(`Seen in ${id}`)));
  ana.edit((tr) => tr.insert(0, blocks));
  const base = ana.take();
  const at = (doc, index) => {
    let position = 0;
    for (let i = 0; i < index; i++) position += doc.child(i).nodeSize;
    return position;
  };
  const type = (index, text) => {
    ana.edit((tr) => tr.insert(at(tr.doc, index) + 3, schema.text(text)));
    return ana.take();
  };
  const typed = [0, 1, 2].flatMap((index) => type(index, `🔥 to ${ids[index]}`));
  const late = [0, 1, 2].map((index) => [`late-${ids[index]}`, type(index, "late")[0]]);
  for (const update of [...base, ...typed]) carl.receive(update);

  const deed = (name, change, client) => {
    client.edit(change);
    const [update] = client.take();
    return [name, update];
  };
  const remove = (tr, index) => {
    const start = at(tr.doc, index);
    tr.delete(start, start + tr.doc.child(index).nodeSize);
  };
  // Each starts from the same page, so Bob has a new tab for each.
  const tab = (id) => {
    const client = new Client(id);
    for (const update of base) client.receive(update);
    return client;
  };
  save("unseen", [
    ...[...base, ...typed].map(update),
    ...late,
    deed("deleted", (tr) => remove(tr, 0), tab(21)),
    deed(
      "moved",
      (tr) => {
        const block = tr.doc.child(1);
        remove(tr, 1);
        tr.insert(at(tr.doc, 3), block);
      },
      tab(22),
    ),
    deed(
      "coded",
      (tr) => {
        const start = at(tr.doc, 2);
        const { nodeSize, textContent } = tr.doc.child(2);
        const code = schema.node("codeBlock", { id: "third" }, schema.text(textContent));
        tr.replaceWith(start, start + nodeSize, code);
      },
      tab(23),
    ),
    deed("seen", (tr) => remove(tr, 0), carl),
  ]);
}

/** Frames of y-websocket, made by y-protocols. */
const messages = () => {
  const client = new Client(9);
  client.edit((tr) => tr.insert(0, schema.node("textBlock", null, schema.text("hi"))));
  const states = new awareness.Awareness(client.doc);
  states.setLocalState({ user: { name: "Ünï 🔥" }, cursor: null });
  const [edit] = client.take();
  const present = awareness.encodeAwarenessUpdate(states, [9]);
  states.setLocalState(null);
  const gone = awareness.encodeAwarenessUpdate(states, [9]);
  states.destroy();
  const frame = (kind, write) =>
    encoded((encoder) => {
      encoding.writeVarUint(encoder, kind);
      write(encoder);
    });
  return [
    ["step-1", frame(0, (encoder) => sync.writeSyncStep1(encoder, client.doc))],
    ["step-2", frame(0, (encoder) => sync.writeSyncStep2(encoder, client.doc))],
    ["update", frame(0, (encoder) => sync.writeUpdate(encoder, edit))],
    ["awareness", frame(1, (encoder) => encoding.writeVarUint8Array(encoder, present))],
    ["awareness-gone", frame(1, (encoder) => encoding.writeVarUint8Array(encoder, gone))],
    ["awareness-query", frame(3, () => {})],
    ["state-vector", Y.encodeStateVector(client.doc)],
    ["full", Y.encodeStateAsUpdate(client.doc)],
    ["edit", edit],
  ];
};
save("messages", messages());

/** Small real inputs for the tests to damage. */
{
  const records = messages();
  for (let seed = 20; seed < 32; seed++) {
    const { log, editor } = session(seed, { clients: 3, edits: 25 });
    records.push(...log.filter((bytes) => bytes.length < 300).map(update));
    records.push(["full", Y.encodeStateAsUpdate(editor.doc)]);
  }
  save("corpus", records);
}

/**
 * Ana's page puts back what she had typed, in two places, and she deletes some of it at once. Her
 * browser sends all that as one update. `added` is every letter in it as Yjs reads it, with its clock.
 */
{
  const ana = new Client(11);
  const blocks = ["first", "second"].map((id) =>
    schema.node("textBlock", { id }, schema.text(`Seen in ${id}`)),
  );
  ana.edit((tr) => tr.insert(0, blocks));
  const base = ana.take();
  const start = ana.doc.store.clients.get(11).at(-1);
  const known = start.id.clock + start.length;
  const typed = (at, text) => ana.edit((tr) => tr.insert(at, schema.text(text)));
  typed(1, "one 🔥 two");
  ana.edit((tr) => tr.delete(5, 8));
  typed(4, " and a half");
  const updates = ana.take();
  const merged = Y.mergeUpdates(updates);
  const { structs } = Y.decodeUpdate(merged);
  const letters = structs.filter(({ content }) => content instanceof Y.ContentString);
  if (letters.some(({ id }) => id.clock < known)) throw new Error("that was there before");
  save("rescued", [
    ...base.map(update),
    ["rescued", merged],
    ...letters.flatMap(({ id, content }) => [
      ["clock", String(id.clock)],
      ["letters", content.str],
    ]),
  ]);
}

/**
 * Ana types here and there in a block that somebody has deleted, corrects some of it, and hears of
 * the deletion only after that. All of it comes as one update. For every place where she typed, the
 * letters that are left are listed as Yjs shows them, with their clocks.
 */
{
  const records = [];
  for (let seed = 1; seed <= 60; seed++) {
    const r = random(seed);
    const author = new Client(1);
    const lines = ["first", "second"].map((id) =>
      schema.node("textBlock", { id }, schema.text(`seen in ${id}`)),
    );
    author.edit((tr) => tr.insert(0, lines));
    const [ana, bob] = [11, 12].map((id) => new Client(id));
    const base = author.take();
    for (const bytes of base) for (const reader of [ana, bob]) reader.receive(bytes);
    bob.edit((tr) => tr.delete(0, tr.doc.child(0).nodeSize));
    const text = ana.root.get(0).get(0);
    const edits = seed === 1 ? 2 : 2 + r.below(9);
    for (let edit = 0; edit < edits; edit++) {
      const end = ana.content.child(0).content.size;
      const at = seed === 1 ? (edit === 0 ? end : 0) : r.below(end + 1);
      if (edit > 0 && seed > 1 && r.chance(0.3)) {
        ana.edit((tr) => tr.delete(1 + at, 1 + Math.min(end, at + 1 + r.below(4))));
      } else {
        const word =
          seed === 1 ? ["hello ", " world"][1 - edit] : `${r.pick(["ab", "øc", "de"])}${edit}`;
        ana.edit((tr) =>
          tr.insert(1 + at, schema.text(word, r.chance(0.2) ? [schema.mark("bold")] : [])),
        );
      }
    }
    records.push(["case", String(seed)]);
    records.push(...base.map(update));
    records.push(...bob.take().map((bytes) => ["deletion", bytes]));
    records.push(["late", Y.mergeUpdates(ana.take())]);
    // What she typed next to each other, whatever became of it, is one place.
    let isInPlace = false;
    for (let item = text._start; item; item = item.right) {
      const isHers = item.id.client === 11;
      if (isHers && !isInPlace) records.push(["place", ""]);
      isInPlace = isHers;
      if (isHers && !item.deleted && item.content instanceof Y.ContentString) {
        records.push(["clock", String(item.id.clock)], ["letters", item.content.str]);
      }
    }
  }
  save("late", records);
}

import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { deleteBlocks, moveDown } from "../flat/moving";
import { splitBlock } from "../flat/text";
import { onLocalUpdate, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { setAttributes } from "./inlinePieces";
import { bodyOf } from "./body";
import { MergeGuard } from "./mergeGuard";

closeClientsAfterEach();

const textOf = (block: Y.XmlElement): string =>
  block
    .toArray()
    .map((child) => (child instanceof Y.XmlText ? child.toJSON() : ""))
    .join("");

/** A person without an editor, whose changes go nowhere by themselves. */
class Person {
  readonly doc = new Y.Doc();
  readonly guard = new MergeGuard(bodyOf(this.doc));
  readonly sent: Uint8Array[] = [];

  constructor(clientId: number) {
    this.doc.clientID = clientId;
    this.doc.on(
      "update",
      (update: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
        if (tr.local) this.sent.push(update);
      },
    );
  }

  /** Writes a block, as a move does after it deleted the original. */
  add(id: string, text: string, name = "textBlock"): Uint8Array {
    const block = new Y.XmlElement(name);
    this.doc.transact(() => {
      bodyOf(this.doc).insert(0, [block]);
      setAttributes(block, { id });
      if (text !== "") block.insert(0, [new Y.XmlText(text)]);
    });
    return this.last();
  }

  delete(index: number): Uint8Array {
    bodyOf(this.doc).delete(index, 1);
    return this.last();
  }

  last(): Uint8Array {
    const update = this.sent.at(-1);
    if (!update) throw new Error("Nothing was changed");
    return update;
  }

  get blocks(): string[] {
    return bodyOf(this.doc)
      .toArray()
      .map((block) =>
        block instanceof Y.XmlElement ? `${block.getAttribute("id") ?? ""}:${textOf(block)}` : "",
      );
  }
}

describe("a copy that was deleted because of another one", () => {
  /** Ana and Bob each have a copy. Ana's page deletes hers, and Bob's goes away as well. */
  function bothGone({ isStored }: { isStored: boolean }) {
    const [ana, bob] = [new Person(20), new Person(10)];
    const [hers, his] = [ana.add("x", "text"), bob.add("x", "text")];
    ana.guard.applyUpdate(his, "remote");
    expect(ana.blocks).toEqual(["x:text"]);
    if (isStored) ana.guard.stored();
    ana.guard.applyUpdate(bob.delete(0), "remote");
    return { ana, bob, hers };
  }

  it("comes back when the other one goes before the deletion is stored", () => {
    const { ana, bob, hers } = bothGone({ isStored: false });
    expect(ana.blocks).toEqual(["x:text"]);
    bob.guard.applyBatch([hers, ...ana.sent.slice(1)], "remote");
    expect(bob.blocks).toEqual(["x:text"]);
  });

  it("stays away when somebody deletes the other one knowing that it is the last", () => {
    expect(bothGone({ isStored: true }).ana.blocks).toEqual([]);
  });
});

it("of several copies everybody keeps the same one, and those that add something", () => {
  const people = [new Person(30), new Person(10), new Person(20)];
  const copies = people.map((person, index) =>
    person.add("x", ["one", "one", "one two"][index] ?? ""),
  );
  for (const [index, person] of people.entries()) {
    person.guard.applyBatch(copies.toSpliced(index, 1), "remote");
    expect(person.blocks.toSorted()).toEqual(["x.20-0:one two", "x:one"]);
  }
});

describe("two people moving one block, of whom one", () => {
  /** What becomes of the block when only one of the two copies was changed. */
  function merged(change: (block: Y.XmlElement) => void, name = "textBlock") {
    const people = [new Person(10), new Person(20)];
    const [first, second] = people.map((person, index) => {
      person.add("x", name === "textBlock" ? "one two" : "", name);
      const block = bodyOf(person.doc).get(0);
      if (index === 1 && block instanceof Y.XmlElement) change(block);
      return person.sent.splice(0);
    });
    const [ana, bob] = people;
    ana?.guard.applyBatch(second ?? [], "remote");
    bob?.guard.applyBatch(first ?? [], "remote");
    const pages = people.map(({ doc }) => bodyOf(doc).toJSON());
    expect(pages[0]).toBe(pages[1]);
    return pages[0]?.replace(/ id="x[^"]*"/g, "");
  }

  it.each<[string, Parameters<typeof merged>, string]>([
    [
      "describes the image",
      [(image) => image.setAttribute("alt", "A cat"), "image"],
      '<image alt="A cat"></image>',
    ],
    [
      "makes it a to-do",
      [(block) => block.setAttribute("kind", "todo")],
      '<textblock kind="todo">one two</textblock>',
    ],
    [
      "makes a word bold",
      [
        (block) => {
          const text = block.get(0);
          if (text instanceof Y.XmlText) text.format(0, 3, { bold: {} });
        },
      ],
      "<textblock>one two</textblock><textblock><bold>one</bold> two</textblock>",
    ],
  ])("%s", (_name, change, expected) => {
    expect(merged(...change)).toBe(expected);
  });

  it.each([
    ["describes the image", "image", "alt"],
    ["chooses another view of a database", "databaseBlock", "viewId"],
  ])("%s and the other does too: both stay", (_what, block, attribute) => {
    const [ana, bob] = [new Person(10), new Person(20)];
    const copies = [ana, bob].map((person, index) => {
      person.add("x", "", block);
      const element = bodyOf(person.doc).get(0);
      if (element instanceof Y.XmlElement) element.setAttribute(attribute, `Text ${index}`);
      return person.sent.splice(0);
    });
    ana.guard.applyBatch(copies[1] ?? [], "remote");
    expect(
      bodyOf(ana.doc)
        .toJSON()
        .match(/Text \d/g)
        ?.toSorted(),
    ).toEqual(["Text 0", "Text 1"]);
  });
});

describe("the block that an author's page made for lost text, and the server's of the same name", () => {
  /** The server put back "abc". Ana's page did the same, and the server then withdraws "bc". */
  function afterwards(server: number): string[] {
    const [ana, room] = [new Person(200), new Person(server)];
    const hers = ana.add("r200-0", "abc");
    const [block] = [room.add("r200-0", "abc")];
    ana.guard.applyUpdate(block, "remote");
    // It has heard of her block, and not of what she did about its own.
    Y.applyUpdate(room.doc, hers);
    const own = bodyOf(room.doc)
      .toArray()
      .find((one) => one instanceof Y.XmlElement && one._item?.id.client === server);
    const text = own instanceof Y.XmlElement ? own.get(0) : null;
    if (!(text instanceof Y.XmlText)) throw new Error("The server has lost its block");
    text.delete(1, 2);
    ana.guard.applyUpdate(room.last(), "remote");
    return bodyOf(ana.doc)
      .toArray()
      .flatMap((one) => (one instanceof Y.XmlElement ? [textOf(one)] : []));
  }

  it.each([5, 900])("hers stays, whatever the id of the server, such as %i", (server) => {
    expect(afterwards(server)).toEqual(["abc"]);
  });

  it("neither goes when the server's has more text", () => {
    const [ana, room] = [new Person(200), new Person(5)];
    ana.add("r200-0", "ab");
    ana.guard.applyUpdate(room.add("r200-0", "abc"), "remote");
    const texts = bodyOf(ana.doc)
      .toArray()
      .flatMap((one) => (one instanceof Y.XmlElement ? [textOf(one)] : []));
    expect(texts.toSorted()).toEqual(["ab", "abc"]);
  });
});

describe("a line that two people moved at once, before all of that is stored", () => {
  it("stays away when somebody deletes it and something else changes", () => {
    const pair = new Pair(
      ["First", "Milk", "Eggs", "End"].map((text, at) => block(`b${at}`, text)),
    );
    runAt(pair.a, 1, 0, moveDown);
    runAt(pair.b, 1, 0, moveDown);
    expect(pair.merged()).toBe("First | Eggs | Milk | End");
    pair.b.guard.stored();
    runAt(pair.a, 2, 0, deleteBlocks);
    pair.sync();
    runAt(pair.b, 2, 0, deleteBlocks);
    expect(pair.merged()).toBe("First | Eggs");
  });

  it("stays away when whoever wrote it undoes that", () => {
    const pair = new Pair([block("w", "First"), block("z", "End")]);
    const content = [{ type: "text", text: "Milk" }];
    pair.a.editor.commands.insertContentAt(7, { type: "textBlock", content });
    stopCapturing(pair.a);
    pair.sync();
    runAt(pair.a, 1, 0, moveDown);
    runAt(pair.b, 1, 0, moveDown);
    expect(pair.merged()).toBe("First | End | Milk");
    pair.b.guard.stored();
    for (let step = 0; step < 2; step++) pair.a.editor.commands.undo();
    expect(outline(pair.a)).toBe("First | End");
    runAt(pair.b, 0, 0, deleteBlocks);
    expect(pair.merged()).toBe("End");
  });
});

it("a line that two people moved and one of them deletes later stays away, although the other one types on", () => {
  const pair = new Pair(["First", "Milk", "Eggs"].map((text, at) => block(`b${at}`, text)));
  runAt(pair.a, 1, 0, moveDown);
  runAt(pair.b, 1, 0, moveDown);
  const made = [pair.a, pair.b].map((client) => {
    const changes = { count: 0 };
    onLocalUpdate(client, () => (changes.count += 1));
    return { client, changes };
  });
  expect(pair.merged()).toBe("First | Eggs | Milk");
  const stored = made.map(({ changes: { count } }) => count);
  for (const { client } of made) type(client, 0, 0, "!");
  // The move and what became of it is stored, and the last letters are not.
  for (const [index, { client, changes }] of made.entries()) {
    client.guard.stored({ except: changes.count - (stored[index] ?? 0) });
  }
  runAt(pair.b, 2, 0, deleteBlocks);
  expect(pair.merged()).toBe("!!First | Eggs");
});

describe("a line that two people move at once, and both type in it before they hear of that", () => {
  function typed(one: string, other: string): string {
    const pair = new Pair(["First", "Milk", "Eggs"].map((text, at) => block(`b${at}`, text)));
    for (const [person, text] of [
      [pair.a, one],
      [pair.b, other],
    ] as const) {
      runAt(person, 1, 0, moveDown);
      type(person, 2, 4, text);
    }
    // Each gets both changes of the other one at once.
    pair.sync({ asBatch: true });
    return pair.merged();
  }

  it.each([
    [" an", " banana"],
    ["a", "banana"],
    ["s", " and eggs"],
  ])("keeps what each of them typed: '%s' and '%s'", (one, other) => {
    for (const texts of [
      [one, other],
      [other, one],
    ] as const) {
      const page = typed(...texts);
      expect(page).toContain(`Milk${one}`);
      expect(page).toContain(`Milk${other}`);
      expect(page.split("Milk")).toHaveLength(3);
    }
  });
});

it.each(["older", "younger"])(
  "a line that two people move keeps what is left of the %s one after a split",
  (which) => {
    const pair = new Pair(["First", "Milk", "Eggs"].map((text, at) => block(`b${at}`, text)));
    const [one, other] = which === "older" ? [pair.b, pair.a] : [pair.a, pair.b];
    runAt(one, 1, 0, moveDown);
    type(one, 2, 0, "an ");
    runAt(other, 1, 0, moveDown);
    type(other, 2, 0, "a");
    runAt(other, 2, 1, splitBlock);
    pair.sync({ asOne: true });
    expect(pair.merged().split(" | ").toSorted()).toEqual(
      ["Eggs", "First", "Milk", "a", "an Milk"].toSorted(),
    );
  },
);

it("a line that somebody has only moved adds nothing to one in which somebody has typed", () => {
  const pair = new Pair(["First", "Milk", "Eggs"].map((text, at) => block(`b${at}`, text)));
  runAt(pair.a, 1, 0, moveDown);
  runAt(pair.b, 1, 0, moveDown);
  type(pair.a, 2, 4, " and bread");
  pair.sync({ asBatch: true });
  expect(pair.merged()).toBe("First | Eggs | Milk and bread");
});

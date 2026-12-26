import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { setAttributes } from "./inlinePieces";
import { bodyOf } from "./body";
import { MergeGuard } from "./mergeGuard";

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
  add(id: string, text: string): Uint8Array {
    const block = new Y.XmlElement("textBlock");
    this.doc.transact(() => {
      bodyOf(this.doc).insert(0, [block]);
      setAttributes(block, { id });
      block.insert(0, [new Y.XmlText(text)]);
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
    if (isStored) ana.guard.allStored();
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

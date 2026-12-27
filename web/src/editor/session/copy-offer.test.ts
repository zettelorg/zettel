import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { unsentIn } from "./copy-offer";

/**
 * A page with one line that is stored, as two people have it: Ana, whose changes from here on are
 * collected as the ones that are not stored, and Bob, whose changes reach her through the server.
 */
function shared(stored: string) {
  const ana = new Y.Doc();
  ana.clientID = 1;
  const block = new Y.XmlElement("textBlock");
  block.setAttribute("id", "a");
  const line = new Y.XmlText();
  block.insert(0, [line]);
  bodyOf(ana).insert(0, [block]);
  line.insert(0, stored);
  const bob = new Y.Doc();
  bob.clientID = 2;
  Y.applyUpdate(bob, Y.encodeStateAsUpdate(ana));
  const unsent: Uint8Array[] = [];
  ana.on("update", (update: Uint8Array, origin: unknown) => {
    if (origin !== "server") unsent.push(update);
  });
  const hisLine = () => {
    const his = bodyOf(bob).get(0);
    const text = his instanceof Y.XmlElement ? his.get(0) : null;
    if (!(text instanceof Y.XmlText)) throw new Error("Bob has no line");
    return text;
  };
  return {
    type: (at: number, letters: string) => line.insert(at, letters),
    /** Bob writes, the server stores it, and Ana gets it. */
    bobTypes: (at: number, letters: string) => {
      const before = Y.encodeStateVector(bob);
      hisLine().insert(at, letters);
      Y.applyUpdate(ana, Y.encodeStateAsUpdate(bob, before), "server");
    },
    reads: (): string => String(line.toString()),
    offered: () => unsentIn(bodyOf(ana), unsent).text,
  };
}

describe("the words of an offer", () => {
  it("are what was typed, when it stands by itself", () => {
    const page = shared("first");
    page.type(5, " mine");
    expect(page.offered()).toBe(" mine");
  });

  it("are whole when a letter in them was written by somebody else", () => {
    // Both typed in the same line. Where the editor found the letter there already, it wrote none.
    const page = shared("It was saved ");
    page.type(13, "whi");
    page.bobTypes(13, "l");
    page.type(17, "e it was away");
    expect(page.reads()).toBe("It was saved while it was away");
    expect(page.offered()).toBe("while it was away");
  });

  it("are whole when they were typed into a word that is stored", () => {
    const page = shared("first second third");
    page.type(9, "x");
    expect(page.offered()).toBe("secxond");
  });

  it("are whole at the end of a word that is stored, and no more of the line", () => {
    const page = shared("first second");
    page.type(12, "!");
    expect(page.offered()).toBe("second!");
  });

  it("are everything from the first to the last unsent letter of a line", () => {
    const page = shared("one two three four");
    page.type(3, "A");
    page.type(page.reads().indexOf(" four"), "B");
    // What stands between two changes is shown with them: a line is read, not pieced together.
    expect(page.offered()).toBe("oneA two threeB");
  });

  it("do not begin or end in the middle of a word that somebody else wrote next to them", () => {
    const page = shared("");
    page.type(0, "mine");
    page.bobTypes(0, "his");
    expect(page.offered()).toBe(page.reads());
    expect(page.offered()).toHaveLength("hismine".length);
  });
});

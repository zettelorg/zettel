import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { deleteBlocks, moveUp } from "../flat/moving";
import { type Client, onLocalUpdate, select, type } from "../fuzz/client";
import { closeClientsAfterEach, openClient, outline, runAt } from "../fuzz/pair";
import { seedPage } from "../fuzz/seed";
import { blockBy, threeLines, typistAndMover } from "../fuzz/typist";
import type { PutBack } from "./rescue";

closeClientsAfterEach();

describe("what the guard tells about the text it puts back", () => {
  /** Ana types at the end of the first block, which Bob moves. */
  function told(act: (ana: Client, server: (id: string, text: string) => void) => void) {
    const { typist, moves } = typistAndMover(moveUp);
    const putBack: PutBack[] = [];
    typist.guard.onPutBack((one) => putBack.push(...one));
    const changes: Uint8Array[] = [];
    act(typist, (id, text) => changes.push(...blockBy(500, id, text)));
    typist.receive([...moves, ...changes]);
    return { clocks: putBack.flatMap(({ clocks }) => clocks), text: outline(typist) };
  }

  it("adds them in the order in which they read, however often it has to insert", () => {
    const { typist, moves } = typistAndMover(moveUp);
    type(typist, 0, 4, " saved text");
    select(typist, 0, 4);
    // What the server had is in between.
    const server = blockBy(500, "r200-0", "! saved text");
    type(typist, 0, 5, "un");
    type(typist, 0, 12, "ed");
    const from = Y.getState(typist.doc.store, 200);
    typist.receive([...moves, ...server]);
    const { structs } = Y.decodeUpdate(Y.encodeStateAsUpdate(typist.doc));
    const added = structs.filter(({ id }) => id.client === 200 && id.clock >= from);
    const texts = added.flatMap((item) =>
      item instanceof Y.Item && item.content instanceof Y.ContentString ? [item.content.str] : [],
    );
    expect(outline(typist)).toBe("two | one | ! unsaveded text | three");
    expect(texts).toEqual(["un", "ed"]);
  });

  it("names its characters by the clocks they were typed under", () => {
    expect(told((ana) => type(ana, 0, 4, " and 👍"))).toEqual({
      clocks: [[0, 8]],
      text: "two | one! and 👍 | three",
    });
  });

  it("names what was typed in the middle of it by itself, in the order in which it reads", () => {
    const outcome = told((ana) => {
      type(ana, 0, 4, " hello world");
      type(ana, 0, 11, "big ");
    });
    expect(outcome.text).toBe("two | one! hello big world | three");
    expect(outcome.clocks).toEqual([
      [0, 8],
      [13, 4],
      [8, 5],
    ]);
  });

  it("leaves out what the server put back, and what their author had erased", () => {
    const outcome = told((ana, putBackByServer) => {
      type(ana, 0, 4, " saved");
      putBackByServer("r200-0", "! saved");
      // None of this has reached the server: "ve" is gone and " not" is new.
      select(ana, 0, 7, 9);
      ana.editor.commands.deleteSelection();
      type(ana, 0, 5, "not ");
    });
    expect(outcome).toEqual({ clocks: [[7, 4]], text: "two | one | ! not saved | three" });
  });

  it("finds what the server put back when its first character is erased", () => {
    const outcome = told((ana, putBackByServer) => {
      type(ana, 0, 4, " saved");
      putBackByServer("r200-0", "! saved");
      select(ana, 0, 3, 5);
      ana.editor.commands.deleteSelection();
      type(ana, 0, 8, "!!");
    });
    expect(outcome).toEqual({ clocks: [[7, 2]], text: "two | one | ! saved!! | three" });
  });

  it("finds both parts of a line with a page link, which the server put back one by one", () => {
    const { typist, moves } = typistAndMover(moveUp);
    typist.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
    typist.editor.commands.insertContent("2");
    const clock = Y.getState(typist.doc.store, 200) - 1;
    const both = [...blockBy(501, `r200-${clock}`, "2"), ...blockBy(500, "r200-0", "!")];
    typist.receive([...moves, ...both]);
    expect(outline(typist)).toBe("two | one | ! | 2 | three");
    expect(JSON.stringify(typist.editor.getJSON()).split('"p1"')).toHaveLength(2);
  });

  it("puts a page link beside the text that the server put back", () => {
    const { typist, moves } = typistAndMover(moveUp);
    typist.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
    typist.receive([...moves, ...blockBy(500, "r200-0", "!")]);
    const [, , rescued] = typist.editor.getJSON().content;
    expect(rescued?.content).toEqual([
      { type: "text", text: "!" },
      { type: "pageLink", attrs: { pageId: "p1" } },
    ]);
  });
});

describe("the server's block, in which somebody else has written since", () => {
  /** Ana typed "The plan" and, not stored yet, " is not ok". Bob wrote behind what the server put back. */
  function continued(isMoved: boolean): string {
    const { typist, moves } = typistAndMover(moveUp);
    type(typist, 0, 4, "The plan is not ok");
    const [page, log]: [Y.Doc, Uint8Array[]] = [new Y.Doc(), []];
    for (const bytes of [seedPage(threeLines), ...blockBy(500, "r200-0", "!The plan")]) {
      Y.applyUpdate(page, bytes);
    }
    const bob = openClient(Y.encodeStateAsUpdate(page), { index: 3, clientId: 300 });
    onLocalUpdate(bob, (bytes) => log.push(bytes));
    type(bob, 2, 9, " is to meet on Monday");
    if (isMoved) runAt(bob, 2, 0, moveUp);
    typist.receive([...moves, ...blockBy(500, "r200-0", "!The plan"), ...log]);
    return outline(typist);
  }

  it("gets what it lacks in one piece, right behind what the server had", () => {
    expect(continued(false)).toContain("!The plan is not ok is to meet on Monday");
  });

  it("does so when they have moved it, too", () => {
    expect(continued(true)).toContain("!The plan is not ok is to meet on Monday");
  });
});

describe("text that the server has put back", () => {
  it.each([
    ["is not put back again", "r200-0", "two | one | ! | three"],
    ["has a name, and any other block changes nothing", "r200-1", "two | one! | ! | three"],
  ])("%s", (_name, id, expected) => {
    const { typist, moves } = typistAndMover(moveUp);
    typist.receive([...moves, ...blockBy(500, id, "!")]);
    expect(outline(typist)).toBe(expected);
  });

  it("gets the same name from the guard, where it needs a block of its own", () => {
    const { typist, moves } = typistAndMover(deleteBlocks);
    type(typist, 1, 3, "!");
    typist.receive(moves);
    const ids = typist.editor.state.doc.children.map(({ attrs }): unknown => attrs["id"]);
    expect(outline(typist)).toBe("one! | ! | three");
    expect(ids).toEqual(["x", "r200-1", "z"]);
  });
});

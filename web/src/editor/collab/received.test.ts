import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { deleteBlocks, moveBlock, moveDown } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, onLocalUpdate, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, openClient, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";
import { isAlive, spansIn } from "./changes";
import { Lineage } from "./lineage";
import { type Heard, readHeard, Received } from "./received";
import { type Span, spansOf } from "./spans";

closeClientsAfterEach();

/** The text of a block. */
function textOf(pair: Pair, index = 0): Span[] {
  const line = blocksOf(bodyOf(pair.a.doc))[index];
  return line ? spansIn(line, isAlive) : [];
}

/** What of the text that was in the first block Ana finds in Bob's copy of it, by its length. */
function found(pair: Pair, change: (bob: Client) => void, text = textOf(pair)): number[] {
  const body = bodyOf(pair.a.doc);
  const lineage = new Lineage(body);
  const received = new Received(body, lineage);
  let heard: Heard[] = [];
  const receive = pair.a.receive.bind(pair.a);
  pair.a.receive = (updates) => {
    heard = updates.map(readHeard);
    receive(updates);
  };
  pair.a.doc.on("afterTransaction", (transaction) => received.observe(transaction, heard));
  change(pair.b);
  pair.sync({ asOne: true });
  return text.map((span) =>
    spansOf(lineage.aliveOf(span).toDeleteSet()).reduce((sum, { len }) => sum + len, 0),
  );
}

const move = (bob: Client) => runAt(bob, 0, 0, moveBlock(0, { before: 2, indent: 0 }));

it("finds the letters on both sides of what was typed in the block at the same time", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "a longer line")]);
  const typed = (bob: Client) => {
    move(bob);
    type(bob, 1, 2, "--");
  };
  expect(found(pair, typed)).toEqual([4]);
});

it("finds the letters between two page links in code, and the links in their addresses", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "end")]);
  for (const offset of [3, 1]) {
    select(pair.a, 0, offset);
    pair.a.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
  }
  stopCapturing(pair.a);
  pair.sync();
  const code = (bob: Client) => runAt(bob, 0, 0, turnInto({ kind: "code" }));
  expect(found(pair, code)).toEqual([1, 1, 2, 1, 1]);
});

it("finds the letters in a block that was written again twice before anybody heard of it", () => {
  const pair = new Pair([block("y", "a longer line")]);
  runAt(pair.b, 0, 0, splitBlock);
  type(pair.b, 0, 0, "abcd");
  pair.sync();
  const twice = (bob: Client) => {
    runAt(bob, 0, 0, turnInto({ kind: "code" }));
    type(bob, 0, 2, "--");
    runAt(bob, 0, 0, turnInto({ kind: "paragraph" }));
  };
  expect(found(pair, twice)).toEqual([4]);
});

it("takes no half of an emoji for that of another one", () => {
  const pair = new Pair([block("x", "😀!"), block("y", "a longer line")]);
  const typed = (bob: Client) => {
    move(bob);
    select(bob, 1, 0, 3);
    // Both emoji have the same first half.
    bob.editor.view.dispatch(bob.editor.state.tr.insertText("😁"));
  };
  expect(found(pair, typed)).toEqual([0]);
  expect(outline(pair.a)).toBe("a longer line | 😁");
});

it("takes a block for no copy that somebody wrote anew with the name of one that is gone", () => {
  const pair = new Pair([block("x", "Notes and more"), block("y", "end")]);
  const text = textOf(pair);
  const again = (bob: Client) => {
    runAt(bob, 0, 0, deleteBlocks);
    pair.sync();
    const { doc, schema, tr } = bob.editor.state;
    const line = schema.node("textBlock", { id: "x", kind: "paragraph" }, [schema.text("Notes")]);
    bob.editor.view.dispatch(tr.insert(doc.content.size, line));
  };
  expect(found(pair, again, text)).toEqual([0]);
});

describe("text that somebody has written again elsewhere", () => {
  it.each<[string, (bob: Client) => void]>([
    ["by a split", (bob) => runAt(bob, 0, 2, splitBlock)],
    ["by a join", (bob) => runAt(bob, 1, 0, joinBackward)],
    [
      "by a page link in front of it",
      (bob) => {
        select(bob, 0, 2);
        bob.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
      },
    ],
    [
      "by hand, when it is all of it",
      (bob) => {
        select(bob, 0, 0, 4);
        bob.editor.commands.deleteSelection();
        type(bob, 1, 0, "abcd");
      },
    ],
  ])("is found %s", (_name, change) => {
    const pair = new Pair([block("x", "abcd"), block("y", "the longer line")]);
    expect(found(pair, change)).toEqual([4]);
  });

  it("is found behind a page link and a word that are both new", () => {
    const pair = new Pair([block("x", "abcd"), block("y", "end")]);
    const change = (bob: Client) => {
      type(bob, 0, 2, "xy");
      select(bob, 0, 4);
      bob.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: "p1" } });
    };
    expect(found(pair, change)).toEqual([4]);
  });

  it("is found in one piece where something had been deleted in the middle of it", () => {
    const pair = new Pair([block("x", "one"), block("y", "ab--cd")]);
    const text = textOf(pair, 1);
    select(pair.b, 1, 2, 4);
    pair.b.editor.commands.deleteSelection();
    pair.sync();
    expect(found(pair, (bob) => runAt(bob, 1, 0, joinBackward), text)).toEqual([4]);
  });

  it("is not found in two pieces with something in between", () => {
    const pair = new Pair([block("x", "abcd"), block("y", "--")]);
    const typed = (bob: Client) => {
      select(bob, 0, 0, 4);
      bob.editor.commands.deleteSelection();
      type(bob, 1, 2, "cd");
      type(bob, 1, 0, "ab");
    };
    expect(found(pair, typed)).toEqual([0]);
  });

  it("is found by a deletion across two lines", () => {
    const pair = new Pair([block("x", "abcd"), block("y", "the longer line")]);
    const across = ({ editor: { state, view } }: Client) =>
      view.dispatch(state.tr.delete(3, state.doc.child(0).nodeSize + 5));
    expect(found(pair, across, textOf(pair, 1))).toEqual([11]);
    expect(outline(pair.a)).toBe("ablonger line");
  });

  it.each(["b", "d"])("is not found when only a letter of it is there: %s", (letter) => {
    const pair = new Pair([block("x", "abcd"), block("y", "a longer line")]);
    const typed = (bob: Client) => {
      select(bob, 0, 0, 4);
      bob.editor.commands.deleteSelection();
      type(bob, 1, 0, letter);
    };
    expect(found(pair, typed)).toEqual([0]);
  });
});

it("finds a word that somebody else deletes and brings back, and not one that they type there", () => {
  const cut = (client: Client) => {
    select(client, 0, 0, 2);
    client.editor.commands.deleteSelection();
    stopCapturing(client);
  };
  const open = () => new Pair([block("x", "ab and more"), block("y", "end")]);
  const [undone, typed] = [open(), open()];
  const back = found(undone, (bob) => {
    cut(bob);
    undone.sync();
    bob.editor.commands.undo();
  });
  expect(back).toEqual([11]);
  // Ana deletes the word, and Bob writes one in front of it before he hears of that.
  const text = textOf(typed);
  cut(typed.a);
  expect(found(typed, (bob) => type(bob, 0, 0, "xy"), text)).toEqual([9]);
});

it("finds the text of which somebody else has made a new block, by the name of that", () => {
  const pair = new Pair([block("x", "one"), block("y", "end")]);
  type(pair.a, 0, 1, "abcd");
  const text = textOf(pair).filter(({ client }) => client === pair.a.doc.clientID);
  stopCapturing(pair.a);
  pair.sync();
  const [typed] = text;
  if (!typed) throw new Error("Ana has typed something");
  const putBack = (bob: Client) => {
    runAt(bob, 0, 0, deleteBlocks);
    const { schema, tr } = bob.editor.state;
    const id = `r${typed.client}-${typed.clock + 1}`;
    const line = schema.node("textBlock", { id, kind: "paragraph" }, [schema.text("bcx")]);
    bob.editor.view.dispatch(tr.insert(0, line));
  };
  expect(found(pair, putBack, text)).toEqual([2]);
});

it("finds the letters of a block that comes back as it was for whoever had deleted it", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "end")]);
  const text = textOf(pair);
  runAt(pair.b, 0, 0, deleteBlocks);
  stopCapturing(pair.b);
  // Bob has not heard of this, and brings the line back without it.
  type(pair.a, 0, 2, "--");
  const undo = (bob: Client) => {
    pair.sync();
    bob.editor.commands.undo();
  };
  expect(found(pair, undo, text)).toEqual([4]);
});

it("finds the letters that somebody splits off a line that has moved here meanwhile", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "a longer line"), block("z", "end")]);
  const text = textOf(pair);
  runAt(pair.a, 0, 0, moveDown);
  // Ana's own copy does not count here.
  expect(found(pair, (bob) => runAt(bob, 0, 2, splitBlock), text)).toEqual([2]);
});

it("finds what its author has put back into a line that had moved here", () => {
  const pair = new Pair([block("x", "one"), block("y", "end")]);
  type(pair.b, 0, 1, "abcd");
  const [typed] = blocksOf(bodyOf(pair.b.doc)).flatMap((line) =>
    spansIn(line, isAlive).slice(1, 2),
  );
  if (!typed) throw new Error("Bob has typed something");
  const meet = () => {
    runAt(pair.a, 0, 0, moveDown);
    pair.sync();
  };
  expect(found(pair, meet, [typed])).toEqual([4]);
  expect(outline(pair.a)).toBe("end | oabcdne");
});

it("finds the letters that two others have written again, each without knowing of the other", () => {
  const pair = new Pair([block("w", "ab"), block("x", "cd"), block("y", "end")]);
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const own: Uint8Array[] = [];
  onLocalUpdate(third, (update) => own.push(update));
  const text = textOf(pair, 1);
  const both = (bob: Client) => {
    runAt(bob, 1, 0, joinBackward);
    pair.sync();
    runAt(third, 1, 1, splitBlock);
    pair.a.receive(own);
    expect(outline(pair.a)).toBe("abcd | d | end");
    runAt(pair.a, 0, 0, deleteBlocks);
  };
  expect(found(pair, both, text)).toEqual([1]);
});

it("finds what somebody has put back of a copy that was gone when it came", () => {
  const pair = new Pair([block("w", "ab"), block("x", "cde"), block("y", "end")]);
  const text = textOf(pair, 1);
  const meet = ({ editor: { state, view } }: Client) => {
    view.dispatch(state.tr.delete(2, state.doc.child(0).nodeSize + 2));
    runAt(pair.a, 0, 0, deleteBlocks);
  };
  expect(found(pair, meet, text)).toEqual([2]);
  expect(outline(pair.a)).toBe("de | end");
});

it("finds a text that comes back without the letter that somebody else has deleted since", () => {
  const pair = new Pair([block("x", "one two three"), block("y", "end")]);
  const text = textOf(pair);
  const back = (bob: Client) => {
    runAt(bob, 0, 4, splitBlock);
    stopCapturing(bob);
    pair.sync();
    select(pair.a, 1, 1, 2);
    pair.a.editor.commands.deleteSelection();
    type(pair.a, 1, 5, "!");
    pair.sync();
    bob.editor.commands.undo();
    expect(outline(bob)).toContain("one to three");
  };
  expect(found(pair, back, text)).toEqual([12]);
});

it.each(["split first", "moved first"])("does not mix up texts that say the same: %s", (order) => {
  const lines = ["cd", "abcd", "one", "two"].map((text, index) => block(`b${index}`, text));
  const pair = new Pair(lines);
  const [moved, whole] = [textOf(pair)[0], textOf(pair, 1)[0]];
  if (!moved || !whole) throw new Error("There are two lines");
  const rest = { ...whole, clock: whole.clock + 2, len: 2 };
  const steps = [
    (bob: Client) => runAt(bob, outline(bob).split(" | ").indexOf("abcd"), 2, splitBlock),
    (bob: Client) => {
      const before = bob.editor.state.doc.childCount;
      runAt(bob, 0, 0, moveBlock(0, { before, indent: 0 }));
    },
  ];
  if (order === "moved first") steps.reverse();
  const both = (bob: Client) => {
    for (const step of steps) step(bob);
    pair.sync({ asBatch: true });
    expect(outline(pair.a)).toBe("ab | cd | one | two | cd");
    runAt(pair.a, 4, 0, deleteBlocks);
  };
  expect(found(pair, both, [moved, rest])).toEqual([0, 2]);
});

it("takes what somebody writes again for new when they had deleted it themselves", () => {
  const pair = new Pair([block("x", "one"), block("y", "end")]);
  type(pair.b, 0, 1, "abcd");
  stopCapturing(pair.b);
  const typed = blocksOf(bodyOf(pair.b.doc)).flatMap((line) => spansIn(line, isAlive).slice(1, 2));
  const again = (bob: Client) => {
    pair.sync();
    select(bob, 0, 1, 5);
    bob.editor.commands.deleteSelection();
    pair.sync();
    runAt(pair.a, 0, 0, moveDown);
    pair.sync();
    type(bob, 1, 1, "abcd");
  };
  expect(found(pair, again, typed.slice(0, 1))).toEqual([0]);
  expect(outline(pair.a)).toBe("end | oabcdne");
});

it("takes what somebody typed for new although the whole page names an old text that said the same", () => {
  const pair = new Pair([block("x", "ab and more"), block("y", "end")]);
  const text = textOf(pair);
  const typed = (bob: Client) => {
    select(bob, 0, 0, 2);
    bob.editor.commands.deleteSelection();
    pair.sync();
    type(bob, 1, 0, "ab");
    pair.a.receive([Y.encodeStateAsUpdate(bob.doc)]);
  };
  expect(found(pair, typed, text)).toEqual([9]);
});

it("takes a word for new that is written in front of the same word, which nobody has deleted", () => {
  const pair = new Pair([block("x", "Milk"), block("y", "end")]);
  // The binding would write it behind the other one, as nobody can see the difference.
  const lineIn = ({ doc }: Client): Y.XmlText => {
    const text = blocksOf(bodyOf(doc))[0]?.get(0);
    if (!(text instanceof Y.XmlText)) throw new Error("There is a line");
    return text;
  };
  const change = (bob: Client) => {
    lineIn(bob).insert(0, "Milk");
    pair.sync();
    lineIn(pair.a).delete(4, 4);
  };
  expect(found(pair, change)).toEqual([0]);
});

it("takes a word for new that its author types once more after it was put back", () => {
  const pair = new Pair([block("x", "one"), block("y", "end")]);
  type(pair.b, 0, 1, "Milk");
  stopCapturing(pair.b);
  const typed = blocksOf(bodyOf(pair.b.doc)).flatMap((line) => spansIn(line, isAlive).slice(1, 2));
  const again = (bob: Client) => {
    runAt(pair.a, 0, 0, moveDown);
    pair.sync();
    expect(outline(pair.a)).toBe("end | oMilkne");
    type(bob, 1, 7, "Milk");
    pair.sync();
    select(pair.a, 1, 1, 5);
    pair.a.editor.commands.deleteSelection();
  };
  expect(found(pair, again, typed.slice(0, 1))).toEqual([0]);
});

it("finds the word that somebody has cut and put elsewhere, and not one that they typed and deleted", () => {
  const pair = new Pair(["abcd", "a longer line", "end"].map((text, at) => block(`b${at}`, text)));
  const cutAndPaste = (bob: Client) => {
    select(bob, 0, 0, 4);
    bob.editor.commands.deleteSelection();
    type(bob, 2, 0, "abcd");
    type(bob, 1, 0, "abcd");
    select(bob, 1, 0, 4);
    bob.editor.commands.deleteSelection();
  };
  expect(found(pair, cutAndPaste)).toEqual([4]);
});

it("finds a word that was cut beside a line that says the same and was moved", () => {
  const lines = ["abcd", "abcd", "one", "two"].map((text, index) => block(`b${index}`, text));
  const pair = new Pair(lines);
  const text = textOf(pair, 1);
  // The second line is somewhere else here, so that nothing of either is missing.
  runAt(pair.a, 1, 0, moveBlock(1, { before: 4, indent: 0 }));
  const both = (bob: Client) => {
    runAt(bob, 0, 0, moveBlock(0, { before: 3, indent: 0 }));
    select(bob, 0, 0, 4);
    bob.editor.commands.deleteSelection();
    type(bob, 3, 3, "abcd");
  };
  // Ana's own copy does not count here.
  expect(found(pair, both, text)).toEqual([4]);
});

it("does not take what one has typed for the word that another one has cut", () => {
  const pair = new Pair(["abcd", "a longer line", "end"].map((text, at) => block(`b${at}`, text)));
  const third = openClient(Y.encodeStateAsUpdate(pair.b.doc), { index: 2, clientId: 300 });
  const all: Uint8Array[] = [];
  for (const client of [pair.b, third]) onLocalUpdate(client, (update) => all.push(update));
  const both = (bob: Client) => {
    select(bob, 0, 0, 4);
    bob.editor.commands.deleteSelection();
    type(bob, 2, 3, "!");
    type(third, 1, 0, "abcd");
    // Both arrive as one, which the server does with what it has stored together.
    pair.a.receive(all);
  };
  expect(found(pair, both)).toEqual([0]);
});

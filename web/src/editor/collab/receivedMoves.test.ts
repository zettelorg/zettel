import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { deleteBlocks, moveBlock, moveDown } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { type Client, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { found, textOf } from "../fuzz/found";
import { block } from "../fuzz/seed";
import { blocksOf } from "./blocks";
import { bodyOf } from "./body";
import { isAlive, spansIn } from "./changes";

closeClientsAfterEach();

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
    type(bob, 1, 13, "abcd");
    select(bob, 1, 13, 17);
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

it("finds the letters of a line that was moved and then split off as a whole, or in part", () => {
  for (const [offset, count] of [
    [0, 4],
    [2, 4],
  ] as const) {
    const pair = new Pair([block("x", "abcd"), block("y", "one"), block("z", "end")]);
    const change = (bob: Client) => {
      runAt(bob, 0, 0, moveBlock(0, { before: 2, indent: 0 }));
      type(bob, 1, 0, "-");
      runAt(bob, 1, 1 + offset, splitBlock);
    };
    expect(found(pair, change)).toEqual([count]);
  }
});

it("knows the end of a line by what was in front of it and is somewhere else again", () => {
  const pair = new Pair([block("x", "a-a"), block("y", "one"), block("z", "end")]);
  const [line] = textOf(pair);
  if (!line) throw new Error("There is a line");
  const change = (bob: Client) => {
    runAt(bob, 0, 0, moveBlock(0, { before: 2, indent: 0 }));
    const text = blocksOf(bodyOf(bob.doc))[1]?.get(0);
    if (text instanceof Y.XmlText) text.delete(0, 2);
  };
  // The first `a` is gone, and the last one is there.
  expect(
    found(pair, change, [
      { ...line, len: 1 },
      { ...line, clock: line.clock + 2, len: 1 },
    ]),
  ).toEqual([0, 1]);
});

it("finds the letters of a line that was moved, and on both sides of it something typed and deleted", () => {
  const pair = new Pair([block("x", "abcd"), block("y", "one"), block("z", "end")]);
  const change = (bob: Client) => {
    runAt(bob, 0, 0, moveBlock(0, { before: 2, indent: 0 }));
    type(bob, 1, 0, "-");
    type(bob, 1, 5, "!");
    for (const [from, to] of [
      [5, 6],
      [0, 1],
    ] as const) {
      select(bob, 1, from, to);
      bob.editor.commands.deleteSelection();
    }
    type(bob, 1, 4, "+");
  };
  expect(found(pair, change)).toEqual([4]);
});

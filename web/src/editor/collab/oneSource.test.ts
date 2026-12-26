import { expect, it } from "vitest";

import { deleteBlocks, moveBlock, moveUp } from "../flat/moving";
import { joinBackward, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, linesOf, run, select, stopCapturing, type } from "../fuzz/client";
import { closeClientsAfterEach, outline, Pair, runAt } from "../fuzz/pair";
import { block } from "../fuzz/seed";

closeClientsAfterEach();

const toCode = turnInto({ kind: "code" });

const textsOf = ({ editor }: Client): string[] =>
  editor.state.doc.children.map(({ textContent }) => textContent);

const lettersOf = (client: Client): string[] => Array.from(textsOf(client).join("")).toSorted();

/** The letters of which there are fewer in the second list. */
function missing(before: readonly string[], after: readonly string[]): string[] {
  const left = [...after];
  return before.filter((letter) => {
    const at = left.indexOf(letter);
    if (at !== -1) left.splice(at, 1);
    return at === -1;
  });
}

function deleteAcross({ editor }: Client, line: number, offset: number): void {
  const { doc, tr } = editor.state;
  const [above, below] = [linesOf(doc)[line - 1], linesOf(doc)[line]];
  if (above && below) {
    editor.view.dispatch(tr.delete(above.start + above.size, below.start + offset));
  }
}

const moveTo = (client: Client, line: number, before: number): void =>
  runAt(client, line, 0, moveBlock(line, { before, indent: 0 }));

type Act = (client: Client, line: number, offset: number) => void;

/** Code cannot be turned into code once more. */
const toCodeAt: Act = (client, line) => {
  select(client, line, 0);
  run(client, toCode);
};

/** What Ana does with the line `Milk`. */
const ANA: Record<string, Act> = {
  "moves it": (ana, line) => moveTo(ana, line, 4),
  "turns it into code": toCodeAt,
  "joins it": (ana, line) => runAt(ana, line, 0, joinBackward),
  "splits it": (ana, line) => runAt(ana, line, 1, splitBlock),
};

/** What Bob does with it afterwards, wherever its last letters are. */
const BOB: Record<string, Act> = {
  "deletes the word": (bob, line, offset) => {
    select(bob, line, offset, offset + 3);
    bob.editor.commands.deleteSelection();
  },
  "deletes the line": (bob, line) => runAt(bob, line, 0, deleteBlocks),
  "deletes from the line above into it": (bob, line, offset) => deleteAcross(bob, line, offset),
  "moves it": (bob, line) => moveTo(bob, line, line === 0 ? 4 : 0),
  "splits it": (bob, line, offset) => {
    select(bob, line, offset);
    run(bob, splitBlock);
  },
  "turns it into code": toCodeAt,
};

function open(texts: readonly string[], isAnaLow: boolean, asOne = false) {
  const pair = new Pair(texts.map((text, index) => block(`b${index}`, text)));
  const [ana, bob] = isAnaLow ? [pair.a, pair.b] : [pair.b, pair.a];
  /** All that somebody did comes in one message, or even as one change, and is stored then. */
  const meet = () => {
    stopCapturing(ana);
    stopCapturing(bob);
    pair.sync({ asBatch: true, asOne });
    for (const { guard } of [ana, bob]) guard.stored();
  };
  return { ana, bob, meet };
}

/** Ana undoes and does it again. Returns what is missing then. */
function lostByRoundTrip({ ana, meet }: Pick<ReturnType<typeof open>, "ana" | "meet">): string {
  const before = lettersOf(ana);
  for (const step of ["undo", "redo"] as const) {
    ana.editor.commands[step]();
    meet();
  }
  return missing(before, lettersOf(ana)).join("");
}

const either = [true, false];
const ways = either.flatMap((isUndone) =>
  either.flatMap((isAnaLow) => either.map((asOne) => [isUndone, isAnaLow, asOne] as const)),
);
const cases = Object.keys(ANA).flatMap((ana) => Object.keys(BOB).map((bob) => ({ ana, bob })));

it.each(cases)(
  "whoever types a text that they have also moved has not copied it: Ana $ana, Bob $bob",
  ({ ana: first, bob: second }) => {
    const lost: string[] = [];
    for (const typed of ["Milk", "ilk"]) {
      for (const [isUndone, isAnaLow, asOne] of ways) {
        const { ana, bob, meet } = open(["Notes", "Bread", "Milk", ""], isAnaLow, asOne);
        ANA[first]?.(ana, 2, 0);
        meet();
        const line = textsOf(bob).findIndex((text) => text.includes("ilk"));
        const act = BOB[second];
        act?.(bob, line, textsOf(bob)[line]?.indexOf("ilk") ?? 0);
        stopCapturing(bob);
        if (isUndone) bob.editor.commands.undo();
        stopCapturing(bob);
        const notes = textsOf(bob).findIndex((text) => text.startsWith("Notes"));
        type(bob, notes, 5, typed);
        meet();
        const gone = lostByRoundTrip({ ana, meet });
        if (gone !== "") lost.push(`${typed} ${isUndone} ${isAnaLow} ${asOne}: ${gone}`);
      }
    }
    expect(lost).toEqual([]);
  },
);

it.each([
  ["aab", "aba", "a", "ba"],
  ["Notes", "Milk", " and eggs", "ilk"],
  ["Notes", "Milk", "Milk", "ilk"],
  ["Notes", "xyz", "xyz", "xyz"],
  ["Notes", "Buy", "s", "uy"],
])(
  "nor has whoever types what a deletion across two lines had left: %s, %s and %s, typed %s",
  (first, moved, rest, typed) => {
    for (const isAnaLow of [true, false]) {
      const { ana, bob, meet } = open([first, "Bread", moved + rest], isAnaLow);
      runAt(ana, 2, moved.length, splitBlock);
      moveTo(ana, 2, 4);
      meet();
      deleteAcross(bob, 3, 1);
      stopCapturing(bob);
      bob.editor.commands.undo();
      const line = textsOf(bob).indexOf(rest);
      type(bob, line, rest.length, typed);
      meet();
      expect(lostByRoundTrip({ ana, meet })).toBe("");
    }
  },
);

it("nor has whoever types a word again right in front of it", () => {
  for (const isAnaLow of [true, false]) {
    const { ana, bob, meet } = open(["Notes", "Bread", "Milk"], isAnaLow);
    runAt(ana, 2, 0, moveUp);
    meet();
    type(bob, 1, 0, "Milk");
    meet();
    expect(lostByRoundTrip({ ana, meet })).toBe("");
    expect(outline(ana)).toBe("Notes | MilkMilk | Bread");
  }
});

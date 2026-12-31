import { act } from "@testing-library/react";
import type { Fragment, Node } from "@tiptap/pm/model";
import type { Editor, JSONContent } from "@tiptap/core";
import { expect, it } from "vitest";

import type { Block } from "@/api/types";

import { charactersOf } from "../../collab/characters";
import { idOf } from "../../flat/model";
import { Rng } from "../../fuzz/rng";
import { storedPage } from "../../fuzz/seed";
import { displayKind, displayLevel } from "../../schema/kinds";
import { madeId } from "../../schema/ids";
import type { Range } from "../kept";
import { runAsStep } from "../steps";
import { closePagesAfterEach, type OpenPage, openPage, openPairOn } from "../testing";
import { replaceMarked } from "./apply";
import { aboutOf, placeNow, sinceOf } from "./followed";
import { nodesOf } from "./toPage";

/**
 * **After Replace the page is what was before the marked letters, exactly the suggestion, and what was behind them.** What
 * is suggested is what the server reads in the answer of a model (`gen` writes it), so nothing here is a block that only
 * a test would make. The page around it, the ids, and who writes there meanwhile are drawn by chance.
 */

closePagesAfterEach();

interface Case {
  sent: Block[];
  answers: Block[][];
}

const read = import.meta.glob<Case[]>("../../contract/generated/text-help.json", {
  eager: true,
  import: "default",
});
const texts = Object.values(read).flat();

/** A block as somebody reads it: what kind it is, how deep it stands, and what it says. */
interface Read {
  kind: string;
  indent: number;
  says: string;
}

const COMMENT = "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1";
const OWN = ["comment", "color"];

const saysOf = (line: Fragment): string => {
  const said: string[] = [];
  line.forEach((node) => {
    const marks = node.marks.map(({ type }) => type.name).filter((name) => !OWN.includes(name));
    const { id: _id, ...attrs } = node.attrs;
    const words = node.isText
      ? charactersOf([node.text ?? ""])
      : [node.type.name + JSON.stringify(attrs)];
    // Letter by letter: how text is cut into nodes says nothing.
    said.push(...words.map((one) => `${one}${marks.toSorted().join()}`));
  });
  return said.join("·");
};

function kindOf({ type, attrs }: Node): string {
  if (type.name !== "textBlock") return type.name;
  const kind = displayKind(attrs["kind"]);
  if (kind === "heading") return `heading ${displayLevel(attrs["level"])}`;
  return kind === "todo" ? `todo ${attrs["checked"] === true}` : kind;
}

const readOf = (node: Node, line = node.content): Read => ({
  kind: kindOf(node),
  indent: Number(node.attrs["indent"]),
  says: node.inlineContent
    ? saysOf(line)
    : node.children
        .map((row) => row.children.map((cell) => saysOf(cell.content)).join(" | "))
        .join(" / "),
});

const joined = (...lines: string[]): string => lines.filter((line) => line !== "").join("·");

/** What the page may be between what was not touched: where a line was marked in part, its rest goes on or stands alone. */
function possible(
  first: Read & { head: string },
  last: Read & { tail: string },
  nodes: readonly Node[],
): Read[][] {
  const said = nodes.map((node) => readOf(node));
  const isOneLine = Object.is(first, last);
  const [only] = nodes;
  if (isOneLine && nodes.length === 1 && only?.inlineContent && (first.head || last.tail)) {
    if (only.type.name === "textBlock")
      return [[{ ...first, says: joined(first.head, said[0]?.says ?? "", last.tail) }]];
  }
  const begins = (all: Read[]): Read[][] => {
    const [next, ...rest] = all;
    if (first.head === "" || !next) return [all];
    return [
      [{ ...first, says: first.head }, ...all],
      [{ ...next, says: joined(first.head, next.says) }, ...rest],
    ];
  };
  const ends = (all: Read[]): Read[][] => {
    const next = all.at(-1);
    if (last.tail === "" || !next) return [all];
    return [
      [...all, { ...last, says: last.tail }],
      [...all.slice(0, -1), { ...next, says: joined(next.says, last.tail) }],
    ];
  };
  return begins(said).flatMap(ends);
}

const bare = ({ kind, says }: Read): string => `${kind}: ${says}`;

/** What stands at the edges of the range, before anything is replaced. */
function around(doc: Node, { from, to }: Range) {
  const [$from, $to] = [doc.resolve(from), doc.resolve(to)];
  const [start, end] = [doc.child($from.index(0)), doc.child($to.index(0))];
  const head = saysOf(start.content.cut(0, $from.parentOffset));
  const tail = saysOf(end.content.cut($to.parentOffset));
  const first = { ...readOf(start), head, tail };
  return {
    above: doc.children.slice(0, $from.index(0)),
    below: doc.children.slice($to.index(0) + 1),
    first,
    last: start === end ? first : { ...readOf(end), head, tail },
  };
}

function expectReplaced(before: Node, range: Range, nodes: readonly Node[], now: Node): void {
  const { above, below, first, last } = around(before, range);
  above.forEach((node, n) => expect(now.maybeChild(n)?.eq(node), `above ${n}`).toBe(true));
  below
    .toReversed()
    .forEach((node, n) =>
      expect(now.maybeChild(now.childCount - 1 - n)?.eq(node), `below ${n}`).toBe(true),
    );
  const middle = now.children.slice(above.length, now.childCount - below.length);
  const shown = middle.map((node) => bare(readOf(node))).join("\n");
  expect(possible(first, last, nodes).map((page) => page.map(bare).join("\n"))).toContain(shown);
  const ids = now.children.map(idOf);
  expect(ids).not.toContain(null);
  expect(new Set(ids).size).toBe(ids.length);
  const mentions: unknown[] = [];
  now.descendants((node) => {
    if (node.type.name === "mention") mentions.push(node.attrs["id"]);
  });
  expect(mentions).not.toContain(null);
  expect(new Set(mentions).size).toBe(mentions.length);
}

const line = (id: string, text: string, attrs: object = {}): JSONContent => ({
  type: "textBlock",
  attrs: { id, ...attrs },
  content: [{ type: "text", text }],
});

const contentOf = (node: Node): JSONContent =>
  node.isText
    ? {
        type: "text",
        text: node.text ?? "",
        marks: node.marks.map(({ type, attrs }) => ({ type: type.name, attrs })),
      }
    : { type: node.type.name, attrs: node.attrs, content: node.children.map(contentOf) };

interface Drawn {
  page: Uint8Array;
  /** The marked text, by the first and the last letter of it. */
  rangeIn: (doc: Node) => Range;
}

/** The text of a case on a page, with something above and below it, and perhaps more in its first and its last line. */
function drawPage(editor: Editor, sent: readonly Block[], random: Rng): Drawn {
  const deeper = random.int(3);
  const [head, tail] = [random.pick(["", "Before "]), random.pick(["", " after"])];
  const comment = random.int(2) === 0;
  const blocks = nodesOf(editor.schema, sent).map((node, n): JSONContent => {
    const json = contentOf(node);
    const text = (words: string): JSONContent[] =>
      words === "" ? [] : [{ type: "text", text: words }];
    const marked = (json.content ?? []).map((piece) =>
      comment && piece.type === "text"
        ? {
            ...piece,
            marks: [...(piece.marks ?? []), { type: "comment", attrs: { threadId: COMMENT } }],
          }
        : piece,
    );
    return {
      ...json,
      attrs: { ...json.attrs, indent: Number(json.attrs?.["indent"]) + deeper },
      ...(node.isTextblock && {
        content: [
          ...(n === 0 ? text(head) : []),
          ...(node.type.name === "textBlock" ? marked : (json.content ?? [])),
          ...(n === sent.length - 1 ? text(tail) : []),
        ],
      }),
    };
  });
  const above = [
    line("a0", "Above", { kind: "bulleted" }),
    line("a1", "Nested", { kind: "bulleted", indent: 1 }),
  ];
  const below = [line("z0", "Under it", { indent: deeper }), line("z1", "Below")];
  return {
    page: storedPage([...above, ...blocks, ...below]),
    rangeIn: (doc) => {
      const at = (n: number) =>
        doc.children.slice(0, n).reduce((sum, one) => sum + one.nodeSize, 0);
      const last = above.length + blocks.length - 1;
      const end = at(last) + doc.child(last).nodeSize - 1 - tail.length;
      return { from: at(above.length) + 1 + head.length, to: end };
    },
  };
}

/** Ids as nobody would send them, in some of the runs. */
function withOtherIds(blocks: readonly Block[], random: Rng): Block[] {
  const all = blocks.map(({ id }) => id);
  const change = random.int(5);
  return blocks.map((block) => {
    if (change === 1) return { ...block, id: null };
    if (change === 2) return { ...block, id: random.pick([...all, null]) };
    if (change === 3)
      return { ...block, id: madeId(random.pick(["z0", "a1", "none", "s0", "s1"])) };
    return block;
  });
}

function replace(page: OpenPage, range: Range, nodes: readonly Node[]): void {
  act(() => {
    runAsStep(page.editor, "help", (state, dispatch) => {
      const tr = replaceMarked(state, range, nodes);
      if (tr) dispatch?.(tr);
      return tr !== null;
    });
  });
}

type Place = "above" | "head" | "inside" | "tail" | "below";

/** Writes a word where somebody else has the caret: in front of the marked text, in it, or behind it. */
function writeBeside({ editor }: OpenPage, { from, to }: Range, random: Rng): Place {
  const { doc } = editor.state;
  const line = doc.resolve(from).parent;
  const offset = doc.resolve(from).parentOffset;
  const end = Math.min(line.content.size, offset + to - from);
  const first = line.textBetween(offset, end, " ", "x").indexOf(" ");
  // Behind the first word that is marked. Where there is only one, nobody writes in it.
  const places: [Place, number][] = [
    ["above", 1],
    ["head", from],
    ["tail", to],
    ["below", doc.content.size - 1],
    ...(first === -1 ? [] : [["inside", from + first] satisfies [Place, number]]),
  ];
  const [place, at] = random.pick(places);
  act(() => editor.view.dispatch(editor.state.tr.insertText("Zz", at)));
  return place;
}

/** One text, one answer: somebody else writes beside it before Replace is pressed, or at that moment, or not at all. */
function replaceOnce({ sent, answer }: { sent: Block[]; answer: Block[] }, random: Rng): void {
  const maker = openPage(["x"]);
  const { page, rangeIn } = drawPage(maker.editor, sent, random);
  const { a, b, sync } = openPairOn(page);
  const { editor } = a;
  const about = aboutOf(editor.state, { is: "marked", range: rangeIn(editor.state.doc) });
  if (about?.is !== "marked") throw new Error("nothing is marked");
  expect(about.blocks).toEqual(sent);
  const write = () => writeBeside(b, rangeIn(b.editor.state.doc), random);
  const moment = random.pick(["before", "with it", "never"]);

  const before = moment === "before" ? write() : null;
  sync();
  expect(sinceOf(editor.state, about)).toBe(before === "inside" ? "changed" : "same");
  const [old, range] = [editor.state.doc, placeNow(editor.state, about)];
  if (range === null) throw new Error("the text is gone");
  const nodes = nodesOf(editor.schema, withOtherIds(answer, random));
  if (nodes.length === 0) return;
  const written = moment === "with it" ? write() : before;
  replace(a, range, nodes);
  expectReplaced(old, range, nodes, editor.state.doc);

  act(() => {
    editor.commands.undo();
  });
  expect(editor.state.doc.eq(old)).toBe(true);
  act(() => {
    editor.commands.redo();
  });
  sync();
  expect(b.editor.state.doc.toJSON()).toEqual(editor.state.doc.toJSON());
  // What somebody writes is there once, if it is not in the text that has gone.
  const times = editor.state.doc.textContent.split("Zz").length - 1;
  if (written !== null && written !== "inside") expect(times, `written ${written}`).toBe(1);
}

it.each(texts.map((text, number) => [number, text] as const))(
  "is what was around the marked text %i, and the suggestion",
  (number, { sent, answers }) => {
    const random = new Rng(1000 + number);
    for (const answer of answers) replaceOnce({ sent, answer }, random);
  },
);

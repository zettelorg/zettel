/** For `followed.test.ts`: letters that can be told apart from others that say the same. */

import { type JSONContent } from "@tiptap/core";

import { type Client, linesOf } from "../fuzz/client";
import { storedPage } from "../fuzz/seed";
import { bodyOf } from "./body";
import { everythingIn } from "./inlinePieces";
import { holdersOf } from "./textSlots";

/**
 * Each letter that is followed has a tag of its own, which is a mark that nobody reads but this test: it goes
 * wherever the letter is written again. Whatever is typed or pasted has none, whatever it says.
 */
const TAG = "tag ";

/** The page with a tag on each letter from the first to the second place, both a line and an offset in it. */
export function taggedPage(
  lines: readonly string[],
  [line, offset]: readonly [number, number],
  [toLine, toOffset]: readonly [number, number],
): Uint8Array {
  let count = 0;
  const block = (text: string, index: number): JSONContent => {
    const from = index < line ? text.length : index === line ? offset : 0;
    const to = index > toLine ? 0 : index === toLine ? toOffset : text.length;
    const content = text.split("").map((letter, at) => {
      if (at < from || at >= to) return { type: "text", text: letter };
      const mark = { type: "comment", attrs: { threadId: `${TAG}${count++}` } };
      return { type: "text", text: letter, marks: [mark] };
    });
    return { type: "textBlock", attrs: { id: `b${index}`, indent: 0 }, content };
  };
  return storedPage(lines.map(block));
}

interface Line {
  start: number;
  text: string;
  /** Which of the tagged letters are where in it. */
  tagged: { at: number; tag: string }[];
}

const nameOf = (client: number, clock: number): string => `${client}:${clock}`;

/** The name in Yjs of each letter of each line. A letter keeps it for as long as it is not written again. */
const namesIn = ({ doc }: Client): string[][] =>
  holdersOf(bodyOf(doc)).map((holder) =>
    [...everythingIn(holder)]
      .filter(({ item }) => !item.deleted)
      .flatMap(({ item: { id }, node, ...written }) =>
        Array.from({ length: node || !("text" in written) ? 1 : written.text.length }, (_, at) =>
          nameOf(id.client, id.clock + at),
        ),
      ),
  );

/** The tags by the names that their letters had at first. */
export type First = ReadonlyMap<string, string>;

/**
 * Where the tagged letters are. An undo of Yjs can take the mark off a letter that stays: it takes back the marks
 * that parted what was typed from what stood around it, and somebody may have typed there as well. A letter that
 * was never written again is known all the same.
 */
export function readLines(client: Client, first: First = new Map()): Line[] {
  const { doc } = client.editor.state;
  const names = namesIn(client);
  return linesOf(doc).map(({ start }, index) => {
    const line: Line = { start, text: "", tagged: [] };
    const parent = doc.resolve(start).parent;
    parent.forEach((node, offset) => {
      line.text += node.text ?? "\ufffc";
      const ids = node.marks.flatMap(({ attrs }) => {
        const id: unknown = attrs["threadId"];
        return typeof id === "string" && id.startsWith(TAG) ? [id] : [];
      });
      for (let at = offset; at < offset + node.nodeSize; at++) {
        const tag = first.get(names[index]?.[at] ?? "") ?? ids[0];
        if (tag !== undefined) line.tagged.push({ at, tag });
      }
    });
    return line;
  });
}

export const firstOf = (client: Client): First => {
  const names = namesIn(client);
  return new Map(
    readLines(client).flatMap(({ tagged }, index) =>
      tagged.map(({ at, tag }) => [names[index]?.[at] ?? "", tag] as const),
    ),
  );
};

/**
 * The model: of the lines that follow each other with nothing but empty ones in between, those that
 * have the most tagged letters, from the first of these to the last. Nowhere if one is there twice.
 */
export function placeByTags(client: Client, first?: First): { from: number; to: number } | null {
  const groups: { from: number; to: number; count: number }[] = [];
  let isOpen = false;
  const lines = readLines(client, first);
  const tags = lines.flatMap(({ tagged }) => tagged.map(({ tag }) => tag));
  if (new Set(tags).size < tags.length) return null;
  for (const { start, text, tagged } of lines) {
    const [one, last] = [tagged[0]?.at, tagged.at(-1)?.at];
    const group = groups.at(-1);
    if (one === undefined || last === undefined) {
      if (text !== "") isOpen = false;
    } else if (isOpen && group) {
      group.to = start + last + 1;
      group.count += tagged.length;
    } else {
      groups.push({ from: start + one, to: start + last + 1, count: tagged.length });
      isOpen = true;
    }
  }
  const [most] = groups.toSorted((a, b) => b.count - a.count);
  return most ? { from: most.from, to: most.to } : null;
}

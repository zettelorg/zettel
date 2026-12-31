import { getNodeType, type JSONContent } from "@tiptap/core";
import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { type Client, linesOf, onLocalUpdate } from "../fuzz/client";
import { type OperationName, perform } from "../fuzz/operations";
import { closeClientsAfterEach, openClient } from "../fuzz/pair";
import { Rng } from "../fuzz/rng";
import { storedPage } from "../fuzz/seed";
import { bodyOf } from "./body";
import { type Letters, lettersIn, placeOfLetters } from "./followed";
import { everythingIn } from "./inlinePieces";
import { holdersOf } from "./textSlots";

closeClientsAfterEach();

/**
 * Each letter that is followed has a tag of its own, which is a mark that nobody reads but this test: it goes
 * wherever the letter is written again. Whatever is typed or pasted has none, whatever it says.
 */
const TAG = "tag ";

/** The page with a tag on each letter from the first to the second place, both a line and an offset in it. */
function taggedPage(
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
type First = ReadonlyMap<string, string>;

/**
 * Where the tagged letters are. An undo of Yjs can take the mark off a letter that stays: it takes back the marks
 * that parted what was typed from what stood around it, and somebody may have typed there as well. A letter that
 * was never written again is known all the same.
 */
function readLines(client: Client, first: First = new Map()): Line[] {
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

const firstOf = (client: Client): First => {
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
function placeByTags(client: Client, first?: First): { from: number; to: number } | null {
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

/** All of them, as somebody knows them who has marked them before anything was changed. */
function follow(client: Client): Letters {
  const range = placeByTags(client);
  if (!range) throw new Error("Nothing is tagged");
  return lettersIn(client.editor.state, range);
}

/** Whether they are all in one place, and nothing else in it. */
function areAlone(client: Client): boolean {
  const place = placeByTags(client);
  return readLines(client).every(({ start, text, tagged }) =>
    Array.from({ length: text.length }, (_, at) => start + at).every(
      (at) =>
        tagged.some((one) => one.at === at - start) ===
        (place !== null && at >= place.from && at < place.to),
    ),
  );
}

const countOf = (letters: Letters): number => letters.reduce((sum, { len }) => sum + len, 0);

/** Not with some of them gone: an undo would bring back what they have not marked then. */
function markAgain(person: Person): void {
  const letters = placeByTags(person.client) ? follow(person.client) : [];
  if (countOf(letters) === countOf(person.letters)) person.letters = letters;
}

/** A person of a trace, with what they follow and what others have not got yet. */
interface Person {
  client: Client;
  letters: Letters;
  outbox: Uint8Array[];
  first: First;
}

function open(page: Uint8Array, clientIds: readonly number[]): Person[] {
  return clientIds.map((clientId, index) => {
    const client = openClient(page, { index, clientId });
    const outbox: Uint8Array[] = [];
    onLocalUpdate(client, (update) => outbox.push(update));
    return { client, letters: follow(client), outbox, first: firstOf(client) };
  });
}

/** Everybody gets what the others have done: one after the other, as one update, or all in one go. */
function sync(people: readonly Person[], how: "each" | "one" | "batch"): void {
  while (people.some(({ outbox }) => outbox.length > 0)) {
    const sent = people.map(({ outbox }) => outbox.splice(0));
    for (const [index, updates] of sent.entries()) {
      if (updates.length === 0) continue;
      const ready = how === "one" ? [Y.mergeUpdates(updates)] : updates;
      const batches = how === "batch" ? [ready] : ready.map((update) => [update]);
      for (const { client } of people.filter((_person, at) => at !== index)) {
        batches.forEach((batch) => client.receive(batch));
      }
    }
  }
}

type Place = { from: number; to: number } | null;

const said = ({ editor }: Client, place: Place): string =>
  place === null
    ? "nowhere"
    : `${place.from}-${place.to} "${editor.state.doc.textBetween(place.from, place.to, "|", "*")}"`;

/** How the place that was found is wrong, if it is. */
type Wrong =
  /** It is of other words: this is never excused. */
  | "other"
  /** The letters are there, or more of them, and somebody is told that they are gone. */
  | "lost";

/** Whether nothing but tagged letters, what was typed among them, and empty lines are in the place. */
function isOfTags({ client, first }: Person, { from, to }: { from: number; to: number }): boolean {
  const lines = readLines(client, first).filter(
    ({ start, text }) => text !== "" && start < to && start + text.length > from,
  );
  const tagged = lines.flatMap((line) => line.tagged.map(({ at }) => line.start + at));
  const isWhole = lines.every((line) => line.tagged.length > 0);
  return isWhole && tagged.includes(from) && tagged.includes(to - 1);
}

function wrongWith(person: Person): Wrong | null {
  const { client, letters, first } = person;
  const [found, real] = [placeOfLetters(client.editor.state, letters), placeByTags(client, first)];
  if (found?.from === real?.from && found?.to === real?.to) return null;
  return found !== null && !isOfTags(person, found) ? "other" : "lost";
}

/** What is typed says the same as something that is there, and has no tag, also in the middle of tagged words. */
function typePlainly({ editor }: Client, at: number, text: string): void {
  const { schema, tr } = editor.state;
  editor.view.dispatch(tr.insert(at, schema.text(text)));
}

const WORDS = ["fox", "TODO", "lazy", " ", "o", "Notes"];

const OPERATIONS: readonly (readonly [OperationName | "say" | "sayLines" | "sayOver", number])[] = [
  ["say", 30],
  ["sayLines", 3],
  ["sayOver", 6],
  ["split", 16],
  ["join", 12],
  ["moveUp", 8],
  ["moveDown", 8],
  ["drop", 6],
  ["indent", 2],
  ["turnInto", 3],
  ["deleteBlock", 4],
  ["deleteRange", 10],
  ["link", 2],
  ["undo", 16],
  ["redo", 8],
];

function act(rng: Rng, client: Client): string {
  const name = rng.weighted(OPERATIONS);
  if (name === "say") {
    const line = rng.pick(linesOf(client.editor.state.doc));
    const [offset, word] = [rng.int(line.size + 1), rng.pick(WORDS)];
    typePlainly(client, line.start + offset, word);
    return `say ${word} at ${line.start + offset}`;
  }
  if (name === "sayOver") {
    const { start, size } = rng.pick(linesOf(client.editor.state.doc));
    const [one, other] = [rng.int(size + 1), rng.int(size + 1)];
    const [from, to] = [start + Math.min(one, other), start + Math.max(one, other)];
    const { schema, tr } = client.editor.state;
    client.editor.view.dispatch(tr.replaceWith(from, to, schema.text(rng.pick(WORDS))));
    return `sayOver ${from}-${to}`;
  }
  if (name === "sayLines") {
    const { doc, schema, tr } = client.editor.state;
    const line = (text: string) => getNodeType("textBlock", schema).create(null, schema.text(text));
    const at = rng.pick([0, ...linesOf(doc).map(({ start, size }) => start + size + 1)]);
    client.editor.view.dispatch(tr.insert(at, [line(rng.pick(WORDS)), line(rng.pick(WORDS))]));
    return `sayLines at ${at}`;
  }
  const [line, offset, extra] = [rng.next(), rng.next(), rng.next()];
  perform(client, { name, line, offset, extra }, () => "p");
  return name;
}

const LINES = [
  "TODO",
  "Notes",
  "The fox jumps over the lazy dog",
  "Notes from Monday",
  "x",
  "TODO",
];

/** Who writes. `turns`: each gets what the other one did before going on. `at once`: only now and then. */
type Mode = "alone" | "turns" | "at once";

function begin(rng: Rng, mode: Mode): Person[] {
  const line = rng.int(LINES.length);
  const last = Math.min(line + Number(rng.chance(0.3)), LINES.length - 1);
  const [first, end] = [LINES[line] ?? "", LINES[last] ?? ""];
  const from = rng.int(first.length);
  const to = last === line ? from + 1 + rng.int(first.length - from) : 1 + rng.int(end.length);
  return open(taggedPage(LINES, [line, from], [last, to]), mode === "alone" ? [100] : [100, 200]);
}

/** What went wrong in a trace first, with all that led to it. */
function trace(seed: number, mode: Mode): { wrong: Wrong; steps: string } | null {
  const rng = new Rng(seed);
  const people = begin(rng, mode);
  const steps: string[] = [];
  const isSync = (step: number) => (mode === "turns" ? step % 2 === 1 : rng.chance(0.3));
  for (let step = 0; step < 24; step++) {
    if (people.length > 1 && isSync(step)) {
      const how = rng.pick(["each", "one", "batch"] as const);
      steps.push(`sync ${how}`);
      sync(people, how);
    } else {
      const { client } = rng.pick(people);
      steps.push(`${client.index} ${act(rng, client)}`);
    }
    // Somebody can mark them at any time, whatever was done before.
    if (step === 4) people.filter(({ client }) => areAlone(client)).forEach(markAgain);
    for (const person of people) {
      const wrong = wrongWith(person);
      if (wrong === null) continue;
      const { client, letters } = person;
      const found = said(client, placeOfLetters(client.editor.state, letters));
      const real = said(client, placeByTags(client, person.first));
      steps.push(`${client.index} found ${found}, and they are ${real}`);
      return { wrong, steps: `seed ${seed}: ${steps.join("; ")}` };
    }
  }
  return null;
}

/**
 * For many traces, in `web/`: `VITE_FOLLOW_TRACES=2000 pnpm vitest run src/editor/collab/followed.test.ts --silent=false`.
 */
const setting: unknown = import.meta.env["VITE_FOLLOW_TRACES"];
const TRACES = typeof setting === "string" ? Number(setting) : 80;

function run(mode: Mode): Record<Wrong, string[]> {
  const wrongs: Record<Wrong, string[]> = { other: [], lost: [] };
  for (let seed = 1; seed <= TRACES; seed++) {
    const wrong = trace(seed, mode);
    if (wrong) wrongs[wrong.wrong].push(wrong.steps);
  }
  if (typeof setting === "string") {
    console.log(`${mode}: ${wrongs.other.length} other, ${wrongs.lost.length} lost of ${TRACES}`);
    console.log([...wrongs.other, ...wrongs.lost.slice(0, 5)].join("\n"));
  }
  return wrongs;
}

it("are followed for somebody who may comment and not edit, without a repair of theirs", () => {
  const people = open(taggedPage(["TODO", "wide", "TODO"], [1, 0], [1, 4]), [100, 200]);
  const [writer, reader] = people;
  if (!writer || !reader) throw new Error("There are two");
  const updates: Uint8Array[] = [];
  onLocalUpdate(writer.client, (update) => updates.push(update));
  perform(writer.client, { name: "moveDown", line: 0.4, offset: 0, extra: 0 }, () => "");
  perform(writer.client, { name: "join", line: 0.9, offset: 0, extra: 0 }, () => "");
  reader.client.guard.applyOnly(updates, "remote");
  expect(reader.client.editor.state.doc.children.map((one) => one.textContent)).toEqual([
    "TODO",
    "TODOwide",
  ]);
  expect(wrongWith(reader)).toBeNull();
  expect(placeOfLetters(reader.client.editor.state, reader.letters)).not.toBeNull();
  expect(reader.outbox).toEqual([]);
});

it("are what the editor knows them by, and not where the same letter stands", () => {
  const [person] = open(taggedPage(["TODO"], [0, 0], [0, 4]), [100]);
  if (!person) throw new Error("There is one");
  const { client } = person;
  typePlainly(client, 1, "T");
  expect(placeOfLetters(client.editor.state, person.letters)).toEqual({ from: 2, to: 6 });
  const { schema, tr } = client.editor.state;
  client.editor.view.dispatch(tr.replaceWith(1, 6, schema.text("TODO")));
  expect(placeOfLetters(client.editor.state, person.letters)).toBeNull();
  client.editor.commands.undo();
  expect(wrongWith(person)).toBeNull();
  expect(placeOfLetters(client.editor.state, person.letters)).not.toBeNull();
});

describe("letters that are followed", { timeout: 3_600_000 }, () => {
  it("are found exactly where they are, or nowhere once they are gone, after any edits and undos", () => {
    expect(run("alone")).toEqual({ other: [], lost: [] });
  });

  it("are so for each of two people who take turns", () => {
    expect(run("turns")).toEqual({ other: [], lost: [] });
  });

  // An update of somebody else does not say which text of it is a copy of which, so it is found out by what it says.
  // A few letters that they have moved, and typed beside or typed again in one go, are not known again and count
  // as gone: rather that than other words.
  it("are not taken for others when two write at once, and seldom for gone", () => {
    const { other, lost } = run("at once");
    expect(other).toEqual([]);
    expect(lost.length).toBeLessThan(TRACES / 10);
  });

  it.each([
    ["an undo of what one typed where another one typed as well", 238, "turns"],
    ["an undo brings back a line that another one has divided since", 552, "turns"],
    ["the same word is typed and taken away in one go", 166, "at once"],
    ["the same line is written and joined in one go", 261, "at once"],
    ["the same word is typed twice while it is moved", 411, "at once"],
    ["the same word is typed in front of it while it is moved", 856, "at once"],
  ] as const)("are not taken for others when %s", (_what, seed, mode) => {
    expect(trace(seed, mode)?.wrong).not.toBe("other");
  });
});

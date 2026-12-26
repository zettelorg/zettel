import { type Client, undoManagerOf } from "./client";
import { type Counts, countCharacters } from "./entries";
import { block } from "./seed";
import type { Edit, Revert } from "./sequences";

/** Three lines, of which two say the same. */
export const LINES = [block("x", "ab"), block("y", "cd"), block("z", "cd")];

const linesWith = (letter: string): number =>
  LINES.filter(({ text }) => text.includes(letter)).length;

/**
 * How many texts there are on a page, by letter. Two lines that say the same are two texts, but a second
 * copy of one of them is none. Which of the two somebody deletes cannot be told from outside, so it is
 * the least that there have to be.
 */
export type Texts = Map<string, number>;

export const at = (texts: ReadonlyMap<string, number>, letter: string): number =>
  texts.get(letter) ?? 0;

/** A letter that somebody has typed is there once. */
export const most = (letter: string): number => Math.max(linesWith(letter), 1);

/** Of what is shown, at least one is a text. */
const textsAmong = (letter: string, shown: number, expected: number): number =>
  Math.min(shown, most(letter), Math.max(expected, 1));

interface Meaning {
  added: Texts;
  /** What was there less often than before, which an undo brings back. */
  removed: Texts;
  /** The texts among it. Whoever deletes one of two copies has not deleted a text. */
  discarded: Texts;
}

/** Somebody's page: what it has to show, and what each entry of the undo and redo stacks means. */
export class Page {
  readonly client: Client;
  texts: Texts;
  /** What there was when both had the same. */
  private base: Texts;
  private readonly meanings = new WeakMap<object, Meaning>();

  constructor(client: Client) {
    this.client = client;
    this.texts = new Map<string, number>(this.shown());
    this.base = this.texts;
  }

  shown(): Counts {
    return countCharacters(this.client.editor.state.doc);
  }

  /** Counts the texts anew after a change, and calls back with each letter that was or is there. */
  private count(
    change: () => void,
    expect: (letter: string, before: number, now: number) => number,
  ): Texts {
    const before = this.shown();
    change();
    const now = this.shown();
    const letters = new Set([...before.keys(), ...now.keys()]);
    return new Map(
      [...letters].map((letter) => [
        letter,
        textsAmong(letter, at(now, letter), expect(letter, at(before, letter), at(now, letter))),
      ]),
    );
  }

  edit(act: Edit, change: () => void): string[] {
    const [old, before] = [this.texts, new Map<string, number>(this.shown())];
    const isDeleting = act === "delete";
    this.texts = this.count(change, (letter, before, now) =>
      before === 0 ? now : at(old, letter) - (isDeleting ? Math.max(before - now, 0) : 0),
    );
    const letters = [...this.texts.keys()];
    const more = (one: Texts, other: Texts): Texts =>
      new Map(letters.map((letter) => [letter, Math.max(at(one, letter) - at(other, letter), 0)]));
    const after: Texts = new Map(this.shown());
    const [added, removed] = [more(this.texts, old), more(before, after)];
    const entry = undoManagerOf(this.client).undoStack.at(-1);
    const none = more(old, old);
    const discarded = isDeleting ? more(old, this.texts) : none;
    if (entry) this.meanings.set(entry, { added, removed: isDeleting ? removed : none, discarded });
    const taken = letters.filter((letter) => at(old, letter) > at(this.texts, letter));
    return isDeleting ? [] : taken.map((letter) => `the edit took ${letter}`);
  }

  /** Takes away what was added and brings what was removed, or the other way round. Nothing else. */
  revert(act: Revert): string[] {
    const { undoStack, redoStack } = undoManagerOf(this.client);
    const [from, to] = act === "undo" ? [undoStack, redoStack] : [redoStack, undoStack];
    const [stack, others, old] = [[...from], to.length, this.texts];
    let popped: Meaning[] = [];
    const total = (part: keyof Meaning, letter: string) =>
      popped.reduce((sum, meaning) => sum + at(meaning[part], letter), 0);
    const [takes, brings] =
      act === "undo" ? (["added", "removed"] as const) : (["discarded", "added"] as const);
    const wrong: string[] = [];
    this.texts = this.count(
      () => {
        this.client.editor.commands[act]();
        // Yjs passes over entries that have nothing left to do.
        popped = stack.slice(from.length).flatMap((entry) => this.meanings.get(entry) ?? []);
      },
      (letter, before, now) => {
        const left = at(old, letter) - total(takes, letter);
        if (now < left) wrong.push(`${act} took ${letter}`);
        const mayCome = total(brings, letter);
        if (before === 0 && now > 0 && mayCome === 0) wrong.push(`${act} brought ${letter} back`);
        if (before === 0 && now === 0 && mayCome > 0) wrong.push(`${act} did not bring ${letter}`);
        // It can be there already, where somebody else had written it again.
        return left + Math.min(mayCome, Math.max(now - before, 0));
      },
    );
    const reverse = to.length > others ? to.at(-1) : undefined;
    const sum = (part: keyof Meaning): Texts =>
      new Map([...this.texts.keys()].map((letter) => [letter, total(part, letter)]));
    const meaning = {
      added: sum("added"),
      removed: sum("removed"),
      discarded: sum("discarded"),
    };
    if (reverse) this.meanings.set(reverse, meaning);
    return wrong;
  }

  /** What this page has more or fewer of than there were when both had the same. */
  changeOf(letter: string): number {
    return at(this.texts, letter) - at(this.base, letter);
  }

  /** Returns what is missing after both have got everything. */
  meet(wanted: Texts): string[] {
    const now = this.shown();
    this.texts = new Map(
      [...new Set([...wanted.keys(), ...now.keys()])].map((letter) => [
        letter,
        textsAmong(letter, at(now, letter), at(wanted, letter)),
      ]),
    );
    this.base = this.texts;
    return [...wanted].flatMap(([letter, count]) =>
      at(now, letter) < count ? [`the sync lost ${letter}`] : [],
    );
  }

  /** Whether the page shows a text twice. */
  hasDoubles(): boolean {
    return [...this.shown()].some(([letter, count]) => count > most(letter));
  }
}

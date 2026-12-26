import { type Client, undoManagerOf } from "./client";
import { type Counts, countCharacters } from "./entries";
import type { Edit, Revert } from "./sequences";

type Letters = ReadonlySet<string>;

const without = (letters: Iterable<string>, others: Letters): string[] =>
  [...letters].filter((letter) => !others.has(letter));

interface Meaning {
  added: string[];
  /** Of what there was less than before, which an undo brings back. */
  removed: string[];
  /** What was gone. Whoever deletes one of two copies has not deleted a text. */
  discarded: string[];
}

/**
 * Somebody's page, and what each entry of the undo and redo stacks means. Every letter is there once at
 * first, so it stands for one text, however often it is shown later.
 */
export class Page {
  readonly client: Client;
  /** What there was when both had the same. */
  private base: Letters;
  private readonly meanings = new WeakMap<object, Meaning>();
  /** Undos and redos that did not bring what they were to, as Yjs finds nothing in a block that is gone. */
  unanswered = 0;

  constructor(client: Client) {
    this.client = client;
    this.base = this.letters();
  }

  private shown(): Counts {
    return countCharacters(this.client.editor.state.doc);
  }

  letters(): Letters {
    return new Set(this.shown().keys());
  }

  /** Whoever deletes something may make it disappear, and all other edits nothing. */
  edit(act: Edit, change: () => void): string[] {
    const before = this.shown();
    change();
    const now = this.shown();
    const gone = without(before.keys(), new Set(now.keys()));
    const fewer = [...before].filter(([letter, count]) => (now.get(letter) ?? 0) < count);
    const entry = undoManagerOf(this.client).undoStack.at(-1);
    const isDeleting = act === "delete";
    if (entry) {
      this.meanings.set(entry, {
        added: without(now.keys(), new Set(before.keys())),
        removed: isDeleting ? fewer.map(([letter]) => letter) : [],
        discarded: isDeleting ? gone : [],
      });
    }
    return isDeleting ? [] : gone.map((letter) => `the edit took ${letter}`);
  }

  /** Takes away what was added and brings what was removed, or the other way round. Nothing else. */
  revert(act: Revert): string[] {
    const { undoStack, redoStack } = undoManagerOf(this.client);
    const [from, to] = act === "undo" ? [undoStack, redoStack] : [redoStack, undoStack];
    const [stack, others, before] = [[...from], to.length, this.letters()];
    this.client.editor.commands[act]();
    const now = this.letters();
    // Yjs passes over entries that have nothing left to do.
    const popped = stack.slice(from.length).flatMap((entry) => this.meanings.get(entry) ?? []);
    const all = (part: keyof Meaning) => popped.flatMap((meaning) => meaning[part]);
    const meaning = { added: all("added"), removed: all("removed"), discarded: all("discarded") };
    const reverse = to.length > others ? to.at(-1) : undefined;
    if (reverse) this.meanings.set(reverse, meaning);
    const takes = new Set(act === "undo" ? meaning.added : meaning.discarded);
    const brings = new Set(act === "undo" ? meaning.removed : meaning.added);
    if (without(brings, now).length > 0) this.unanswered += 1;
    return [
      ...without(without(before, now), takes).map((letter) => `${act} took ${letter}`),
      ...without(without(now, before), brings).map((letter) => `${act} brought ${letter} back`),
    ];
  }

  /** Whether the letter has to be there when both have got everything. */
  wants(letter: string, other: Page): boolean {
    const [here, there] = [this.letters().has(letter), other.letters().has(letter)];
    return this.base.has(letter) ? here && there : here || there;
  }

  /** Both have got everything. Returns what is missing. */
  meet(wanted: readonly string[]): string[] {
    this.base = this.letters();
    return without(wanted, this.base).map((letter) => `the sync lost ${letter}`);
  }

  /** Whether the page shows a text twice. */
  hasDoubles(): boolean {
    return [...this.shown().values()].some((count) => count > 1);
  }
}

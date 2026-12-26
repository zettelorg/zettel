import type { Node } from "@tiptap/pm/model";

import { type Client, undoManagerOf } from "./client";
import type { OperationName } from "./operations";

/** How often a page shows each character, wherever that is: text, page links, descriptions. */
export type Counts = ReadonlyMap<string, number>;

export function countCharacters(doc: Node): Counts {
  const counts = new Map<string, number>();
  doc.descendants((node) => {
    const values: unknown[] = [node.text, node.attrs["pageId"], node.attrs["alt"]];
    for (const value of values) {
      for (const char of typeof value === "string" ? value : "") {
        counts.set(char, (counts.get(char) ?? 0) + 1);
      }
    }
  });
  return counts;
}

/** The characters of which there are fewer in the second page, and how many. */
export function missing(before: Counts, after: Counts): Map<string, number> {
  const gone = [...before].flatMap(([char, count]) => {
    const left = after.get(char) ?? 0;
    return left < count ? [[char, count - left] as const] : [];
  });
  return new Map(gone);
}

/** What the operations of one entry did, by the characters that came and went. */
interface Meaning {
  added: Set<string>;
  removed: Set<string>;
}

/**
 * What each entry of an undo stack was meant to do. An undo may take back only what its own entry
 * added, and a redo remove only what it had removed, whatever else the same person has typed.
 */
export class Entries {
  private readonly meanings = new WeakMap<object, Meaning>();

  /** Returns the characters that an undo or a redo may take off the page. */
  observe(client: Client, name: OperationName, act: () => void): ReadonlySet<string> {
    const manager = undoManagerOf(client);
    const { editor } = client;
    const page = countCharacters(editor.state.doc);
    const stack = [...(name === "redo" ? manager.redoStack : manager.undoStack)];
    const others = (name === "redo" ? manager.undoStack : manager.redoStack).length;
    act();
    if (name !== "undo" && name !== "redo") {
      const now = countCharacters(editor.state.doc);
      const change = { added: missing(now, page), removed: missing(page, now) };
      const entry = manager.undoStack.at(-1);
      if (entry && change.added.size + change.removed.size > 0) this.extend(entry, change);
      return new Set();
    }
    const [from, to] =
      name === "undo"
        ? [manager.undoStack, manager.redoStack]
        : [manager.redoStack, manager.undoStack];
    // One that has nothing left to do goes, and the next one is taken with it.
    const popped = stack.slice(from.length).flatMap((entry) => this.meanings.get(entry) ?? []);
    const meaning = {
      added: new Set(popped.flatMap(({ added }) => [...added])),
      removed: new Set(popped.flatMap(({ removed }) => [...removed])),
    };
    // Without a new one there was nothing left to do.
    const reverse = to.length > others ? to.at(-1) : undefined;
    if (reverse) this.meanings.set(reverse, meaning);
    return name === "undo" ? meaning.added : meaning.removed;
  }

  private extend(entry: object, change: Record<keyof Meaning, Counts>): void {
    const { added, removed } = this.meanings.get(entry) ?? { added: [], removed: [] };
    this.meanings.set(entry, {
      added: new Set([...added, ...change.added.keys()]),
      removed: new Set([...removed, ...change.removed.keys()]),
    });
  }
}

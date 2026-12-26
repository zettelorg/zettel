import type { Node } from "@tiptap/pm/model";

import { type Client, undoManagerOf } from "./client";
import type { OperationName } from "./operations";
import { ACCENT } from "./trace";

/** How often a page shows each character, wherever that is: text, page links, descriptions. */
export type Counts = ReadonlyMap<string, number>;

export function countCharacters(doc: Node): Counts {
  const counts = new Map<string, number>();
  doc.descendants((node) => {
    const values: unknown[] = [node.text, node.attrs["pageId"], node.attrs["alt"]];
    for (const value of values) {
      for (const char of typeof value === "string" ? value : "") {
        if (char === ACCENT) continue;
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

/** What the operations of one entry did, by the characters of which there are more or fewer. */
interface Meaning {
  added: Set<string>;
  removed: Set<string>;
  /** Of these, the ones that were gone altogether afterwards. */
  discarded: Set<string>;
}

/** What an operation may do to the characters of a page. */
export interface Allowed {
  takes: ReadonlySet<string>;
  brings: ReadonlySet<string>;
}

/**
 * What each entry of an undo stack was meant to do. An undo may take only what its own entry added,
 * and bring only what it had removed, whatever else the same person has done. A redo the other way
 * round, but whoever deletes one of two copies has not discarded the text.
 */
export class Entries {
  private readonly meanings = new WeakMap<object, Meaning>();

  /** Returns what an undo or a redo may do. All the rest is an edit. */
  observe(client: Client, name: OperationName, act: () => void): Allowed | null {
    const manager = undoManagerOf(client);
    const { editor } = client;
    const page = countCharacters(editor.state.doc);
    const stack = [...(name === "redo" ? manager.redoStack : manager.undoStack)];
    const others = (name === "redo" ? manager.undoStack : manager.redoStack).length;
    act();
    if (name !== "undo" && name !== "redo") {
      const now = countCharacters(editor.state.doc);
      const [more, fewer] = [missing(now, page), missing(page, now)];
      const removed = new Set(fewer.keys());
      const discarded = new Set([...removed].filter((char) => !now.has(char)));
      const change = { added: new Set(more.keys()), removed, discarded };
      const entry = manager.undoStack.at(-1);
      if (entry && change.added.size + change.removed.size > 0) this.extend(entry, change);
      return null;
    }
    const [from, to] =
      name === "undo"
        ? [manager.undoStack, manager.redoStack]
        : [manager.redoStack, manager.undoStack];
    // One that has nothing left to do goes, and the next one is taken with it.
    const popped = stack.slice(from.length).flatMap((entry) => this.meanings.get(entry) ?? []);
    const all = (part: keyof Meaning) => new Set(popped.flatMap((one) => [...one[part]]));
    const [added, removed, discarded] = [all("added"), all("removed"), all("discarded")];
    // Without a new one there was nothing left to do.
    const reverse = to.length > others ? to.at(-1) : undefined;
    if (reverse) this.meanings.set(reverse, { added, removed, discarded });
    return name === "undo"
      ? { takes: added, brings: removed }
      : { takes: discarded, brings: added };
  }

  private extend(entry: object, change: Meaning): void {
    const known = this.meanings.get(entry);
    const all = (part: keyof Meaning) => new Set([...(known?.[part] ?? []), ...change[part]]);
    this.meanings.set(entry, {
      added: all("added"),
      removed: all("removed"),
      discarded: all("discarded"),
    });
  }
}

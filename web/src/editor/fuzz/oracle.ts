import type { Node } from "@tiptap/pm/model";

import { bodyOf } from "../collab/body";
import { originalId } from "../collab/rescue";
import { idOf } from "../flat/model";
import type { Client } from "./client";
import type { OperationName } from "./operations";
import { History } from "./placement";

/** Operations whose purpose is to remove text. */
const DELETING: ReadonlySet<OperationName> = new Set([
  "deleteBlock",
  "deleteRange",
  "deleteRow",
  "deleteColumn",
]);
const HISTORY: ReadonlySet<OperationName> = new Set(["undo", "redo"]);

/** Everything unique a trace uses is in this range: characters, and the ids of page links. */
const TRACKED = /[\u4e00-\u9fff]/g;

/**
 * The characters a page shows, each with the blocks it is in, by the id of the block. A copy that
 * was renamed counts as the block it was copied from.
 */
function visible(doc: Node): Map<string, string[]> {
  const chars = new Map<string, string[]>();
  let id = "";
  doc.descendants((node) => {
    const own = node.isBlock ? idOf(node) : null;
    if (own !== null) id = originalId(own);
    const link: unknown = node.type.name === "pageLink" ? node.attrs["pageId"] : null;
    const content = node.text ?? (typeof link === "string" ? link : "");
    for (const [char] of content.matchAll(TRACKED)) {
      chars.set(char, [...(chars.get(char) ?? []), id]);
    }
  });
  return chars;
}

/**
 * Every character in a trace is unique, so each one can be followed on its own.
 *
 * A character counts as deleted only if some client could see it, that client's own operation made
 * it disappear, and the operation is a deletion, or an undo or redo of that client's own typing or
 * deletion. Splitting, joining, moving, turning into something and pasting write text again; they
 * never excuse a loss. Text that nobody saw deleted must be there at the end. Where people saw two
 * copies, each may have deleted another one.
 */
export class Oracle {
  private readonly author = new Map<string, number>();
  /** How many copies of a character anybody ever saw, and how many were deleted on purpose. */
  private readonly copies = new Map<string, { seen: number; deleted: number }>();
  private readonly deleted = new Set<string>();
  private readonly deletedBy = new Map<number, Set<string>>();
  private readonly typedIn = new Map<string, string>();
  private readonly history = new History();

  add(text: string, author: number): void {
    for (const [char] of text.matchAll(TRACKED)) {
      this.author.set(char, author);
      this.copies.set(char, { seen: 1, deleted: 0 });
    }
  }

  /** Returns what the operation removed although it had no right to. */
  observe(client: Client, name: OperationName, act: () => void): string[] {
    const before = visible(client.editor.state.doc);
    this.history.record(bodyOf(client.doc), name, act);
    const after = visible(client.editor.state.doc);
    for (const [char, [id = ""]] of after) if (!before.has(char)) this.typedIn.set(char, id);
    const wrong: string[] = [];
    for (const [char, { length: seen }] of before) {
      const count = this.copies.get(char) ?? { seen, deleted: 0 };
      const deleted = Math.max(seen - (after.get(char)?.length ?? 0), 0);
      const isAllowed = deleted > 0 && this.mayRemove(client.index, name, char);
      this.copies.set(char, {
        seen: Math.max(count.seen, seen),
        deleted: count.deleted + (isAllowed ? deleted : 0),
      });
      if (deleted < seen) continue;
      if (isAllowed) this.deleted.add(char);
      else wrong.push(char);
    }
    return wrong;
  }

  private mayRemove(client: number, name: OperationName, char: string): boolean {
    const own = this.deletedBy.get(client) ?? new Set<string>();
    const isOwn = this.author.get(char) === client || own.has(char);
    if (!DELETING.has(name) && !(HISTORY.has(name) && isOwn)) return false;
    this.deletedBy.set(client, own.add(char));
    return true;
  }

  private wasDeleted(char: string): boolean {
    const { seen, deleted } = this.copies.get(char) ?? { seen: 1, deleted: 0 };
    return this.deleted.has(char) || deleted >= seen;
  }

  /**
   * Characters that ended up in a block other than the one they were typed into. One that was made for
   * them does not count.
   */
  misplaced({ editor }: Client): string[] {
    const now = visible(editor.state.doc);
    return [...this.typedIn].flatMap(([char, id]) => {
      const [current] = now.get(char) ?? [];
      const isWrong = current !== undefined && current !== id && !/^r\d+-\d+$/.test(current);
      return isWrong ? [`${char}: ${id} -> ${current}`] : [];
    });
  }

  /** What is missing or there more than once, each with the operations to blame. */
  judge(
    { editor }: Client,
    leftOut: string,
  ): { lost: Map<string, string>; duplicated: Map<string, string> } {
    const present = visible(editor.state.doc);
    const lost = new Map<string, string>();
    const duplicated = new Map<string, string>();
    for (const char of this.author.keys()) {
      const count = present.get(char)?.length ?? 0;
      if (count === 0 && !this.wasDeleted(char) && !leftOut.includes(char))
        lost.set(char, this.history.whyLost(char));
      if (count > 1) duplicated.set(char, this.history.whyDuplicated(char));
    }
    return { lost, duplicated };
  }
}

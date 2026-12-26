import type * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { blocksOf } from "../collab/blocks";
import type { Client } from "./client";
import type { OperationName } from "./operations";
import { Order } from "./order";
import { History } from "./placement";
import { TRACKED } from "./trace";
import { followers, onlyPlace, readView, type View } from "./view";

/** Operations whose purpose is to remove text. */
const DELETING: ReadonlySet<OperationName> = new Set([
  "deleteBlock",
  "deleteRange",
  "deleteRow",
  "deleteColumn",
  "describeImage",
]);
const HISTORY: ReadonlySet<OperationName> = new Set(["undo", "redo"]);

/** Operations that write text again although its block stays. */
const REWRITING = ["split", "paste", "link", "undo", "redo"];

/** What only the browser of its author can put back, by its characters. */
export interface Excused {
  /** Page links that are gone because the page of their author is. */
  links: string;
  /** Text the server put back, which has no marks any more. */
  plain: string;
  /**
   * Set where changes overtake each other. Then somebody can see a copy before its original has gone,
   * and delete the only one that will be left.
   */
  hasHalfMoves?: boolean;
}

/** The image that has each character in its description. */
function imagesByAlt(doc: Y.Doc): Map<string, Y.XmlElement> {
  const images = new Map<string, Y.XmlElement>();
  for (const block of blocksOf(bodyOf(doc))) {
    const alt: unknown = block.getAttribute("alt");
    if (typeof alt === "string") images.set(alt, block);
  }
  return images;
}

/** Characters with what is wrong with them, each with the operations to blame. */
export interface Verdict {
  lost: Map<string, string>;
  duplicated: Map<string, string>;
  unmarked: string[];
  scrambled: string[];
}

/**
 * Every character in a trace is unique, so each one can be followed on its own.
 *
 * A character counts as deleted only if some client could see it, that client's own operation made
 * it disappear, and the operation is a deletion, or an undo or redo of that client's own typing or
 * deletion. Splitting, joining, moving, turning into something and pasting write text again; they
 * never excuse a loss. Text that nobody saw deleted must be there at the end. Where people saw two
 * copies, each may have deleted another one, or a page has made one of the two meanwhile.
 *
 * The description of an image is an attribute, and Yjs lets a move win over a change to one. So it
 * has to be there only when the image was moved together with it.
 */
export class Oracle {
  private readonly author = new Map<string, number>();
  private readonly deleted = new Set<string>();
  /** How many copies of a character anybody ever saw, and how many were deleted on purpose. */
  private readonly copies = new Map<string, { seen: number; deleted: number }>();
  /** Characters that were there twice, until somebody's page made one copy of two. */
  private readonly united = new Set<string>();
  private readonly deletedBy = new Map<number, Set<string>>();
  private readonly typedIn = new Map<string, string>();
  private readonly history = new History();
  private readonly order = new Order();
  /** Typed in italics, which no operation here changes. */
  private readonly italic = new Set<string>();
  /** Blocks out of which somebody took italic text. */
  private readonly torn = new Set<string>();
  /** Descriptions of images, and those of them that nobody has moved with their image. */
  private readonly alts = new Set<string>();
  private readonly loose = new Set<string>();

  add(text: string, author: number): void {
    for (const [char] of text.matchAll(TRACKED)) {
      this.author.set(char, author);
      this.copies.set(char, { seen: 1, deleted: 0 });
    }
  }

  /** Somebody gets a change of somebody else. */
  look({ editor, doc, index }: Client, receive: () => void): void {
    const before = readView(editor.state.doc);
    const isOwn = (char: string) => this.author.get(char) === index;
    this.history.recordRepair(bodyOf(doc), isOwn, receive);
    const view = readView(editor.state.doc);
    for (const [char, places] of before) {
      if (places.length > (view.get(char)?.length ?? 0) && view.has(char)) this.united.add(char);
    }
    this.order.learn(view);
    this.order.forgive(view);
    this.forgetMarks(view);
  }

  /**
   * Italics have a beginning and an end in the text. Whoever takes one away, or writes something
   * behind it, takes the italics of what somebody else types there meanwhile.
   */
  private forgetTorn(before: View, after: View, name: OperationName): void {
    const [next, nextNow] = [followers(before), followers(after)];
    for (const [char, [place]] of before) {
      const isTorn =
        name === "mark" ||
        after.get(char)?.[0]?.block !== place?.block ||
        next.get(char) !== nextNow.get(char);
      if (place?.isItalic && isTorn) this.torn.add(place.block);
    }
  }

  private forgetMarks(view: View): void {
    for (const [char, places] of view) {
      if (places.some(({ isCode }) => isCode)) this.italic.delete(char);
    }
  }

  /** Returns what the operation removed although it had no right to. */
  observe(client: Client, name: OperationName, act: () => void): string[] {
    const before = readView(client.editor.state.doc);
    const images = imagesByAlt(client.doc);
    this.order.learn(before);
    this.history.record(bodyOf(client.doc), name, act);
    for (const [char, image] of imagesByAlt(client.doc)) {
      const old = images.get(char);
      if (old && old !== image) this.loose.delete(char);
    }
    const after = readView(client.editor.state.doc);
    this.order.accept(after);
    this.order.learn(after);
    this.order.forgive(after);
    this.learn(before, after);
    this.forgetTorn(before, after, name);
    this.forgetMarks(after);
    return [...before].flatMap(([char, { length: seen }]) =>
      this.countDeleted(client.index, name, char, seen, after.get(char)?.length ?? 0) ? [char] : [],
    );
  }

  private learn(before: View, after: View): void {
    for (const [char, [place]] of after) {
      if (!place) continue;
      if (before.has(char)) {
        if (!place.isItalic) this.italic.delete(char);
        continue;
      }
      this.typedIn.set(char, place.block);
      if (place.isItalic) this.italic.add(char);
      if (place.isAlt) {
        this.alts.add(char);
        this.loose.add(char);
      }
    }
  }

  /** True when all of the character went away and nobody meant that. */
  private countDeleted(
    client: number,
    name: OperationName,
    char: string,
    seen: number,
    left: number,
  ): boolean {
    const count = this.copies.get(char) ?? { seen, deleted: 0 };
    const deleted = Math.max(seen - left, 0);
    const isAllowed = deleted > 0 && this.mayRemove(client, name, char);
    this.copies.set(char, {
      seen: Math.max(count.seen, seen),
      deleted: count.deleted + (isAllowed ? deleted : 0),
    });
    if (left > 0) return false;
    if (isAllowed) this.deleted.add(char);
    return !isAllowed;
  }

  private mayRemove(client: number, name: OperationName, char: string): boolean {
    const own = this.deletedBy.get(client) ?? new Set<string>();
    const isOwn = this.author.get(char) === client || own.has(char);
    // An image goes with one Backspace, and is not text.
    const isMeant = DELETING.has(name) || (HISTORY.has(name) && isOwn) || this.alts.has(char);
    if (!isMeant) return false;
    this.deletedBy.set(client, own.add(char));
    return true;
  }

  private mayBeMissing(char: string, { links, hasHalfMoves = false }: Excused): boolean {
    const { seen, deleted } = this.copies.get(char) ?? { seen: 1, deleted: 0 };
    return (
      this.deleted.has(char) ||
      deleted >= seen ||
      (deleted > 0 && (hasHalfMoves || this.united.has(char))) ||
      this.loose.has(char) ||
      links.includes(char)
    );
  }

  /**
   * Characters that ended up in a block other than the one they were typed into. One that was made for
   * them does not count.
   */
  misplaced({ editor }: Client): string[] {
    const now = readView(editor.state.doc);
    return [...this.typedIn].flatMap(([char, id]) => {
      const current = now.get(char)?.[0]?.block;
      const isWrong = current !== undefined && current !== id && !/^r\d+-\d+$/.test(current);
      return isWrong ? [`${char}: ${id} -> ${current}`] : [];
    });
  }

  /**
   * Splitting a block, or putting a page link into it, writes what is behind that place again. So does
   * an undo with what it restores. What somebody else types there meanwhile stays where the old text
   * was. The page link itself stands beside the text and not in it, so its place is among other
   * links and whole texts. And two people may each put back their own text at the same place.
   */
  private scrambled(view: View): string[] {
    const wasRewritten = (char: string) =>
      REWRITING.some((name) => this.history.wasCopiedBy(char, name));
    return this.order.scrambled(view).flatMap(([first, second]) => {
      if ([first, second].some((char) => onlyPlace(view, char)?.isLink)) return [];
      // It came back in somebody else's copy. Its neighbours knew it as gone.
      if (this.deleted.has(first) || this.deleted.has(second)) return [];
      const authors = [this.author.get(first), this.author.get(second)];
      const isShared =
        (!authors.includes(-1) && authors[0] !== authors[1]) ||
        this.history.werePutBackApart(first, second);
      return isShared || wasRewritten(first) !== wasRewritten(second) ? [] : [first + second];
    });
  }

  judge({ editor }: Client, excused: Excused): Verdict {
    const view = readView(editor.state.doc);
    const lost = new Map<string, string>();
    const duplicated = new Map<string, string>();
    for (const char of this.author.keys()) {
      const count = view.get(char)?.length ?? 0;
      if (count === 0 && !this.mayBeMissing(char, excused)) {
        lost.set(char, this.history.whyLost(char));
      }
      if (count > 1) duplicated.set(char, this.history.whyDuplicated(char));
    }
    const unmarked = [...this.italic].filter((char) => {
      const place = onlyPlace(view, char);
      if (this.torn.has(this.typedIn.get(char) ?? "")) return false;
      return place && !place.isItalic && !place.isCode && !excused.plain.includes(char);
    });
    return { lost, duplicated, unmarked, scrambled: this.scrambled(view) };
  }
}

import type * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { blocksOf } from "../collab/blocks";
import { originalId } from "../schema/ids";
import { idOf } from "../flat/model";
import type { Client } from "./client";
import { type Allowed, countCharacters, Entries } from "./entries";
import type { OperationName } from "./operations";
import { Order } from "./order";
import { History } from "./placement";
import { Strays } from "./strays";
import { Tally } from "./tally";
import { TRACKED } from "./trace";
import { followers, onlyPlace, readView, type Sighting, type View } from "./view";

/** Operations whose purpose is to remove text. */
const DELETING: ReadonlySet<OperationName> = new Set([
  "deleteBlock",
  "deleteHeld",
  "deleteRange",
  "deleteRow",
  "deleteColumn",
  "describeImage",
]);

/** Operations that write new text where the caret is. */
const TYPING: ReadonlySet<OperationName> = new Set(["type", "typeItalic"]);

/** Operations that write text again although its block stays. */
const REWRITING = ["split", "paste", "link", "undo", "redo"];

/** What only the browser of its author can put back, by its characters. */
export interface Excused {
  /** Page links that are gone because the page of their author is. */
  links: string;
  /** Text the server put back, which has no marks any more. */
  plain: string;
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
  /** Why something is missing that nobody has lost. */
  excused: string[];
  unmarked: string[];
  scrambled: string[];
  strayed: string[];
  /** In a line of its own, beside the text that it was typed into. */
  apart: string[];
}

/**
 * Every character in a trace is unique, so each one can be followed on its own.
 *
 * A character counts as deleted only if some client could see it, that client's own operation made
 * it disappear, and the operation is a deletion, or the undo or redo of an entry that typed or
 * deleted it. Splitting, joining, moving, turning into something and pasting write text again; they
 * never excuse a loss. Text that nobody saw deleted must be there at the end. Whoever sees two copies
 * and deletes one has not deleted the text, but whoever undoes that they had typed it has, even if a copy
 * is left. An undo that brings a text back takes back the deletion of that person, and no other one's
 * that they have not heard of. What everybody sees once all has arrived counts as never deleted.
 *
 * The description of an image is an attribute, and Yjs lets a move win over a change to one. So it
 * has to be there only when the image was moved together with it.
 */
export class Oracle {
  private readonly author = new Map<string, number>();
  /** By who has deleted it. */
  private readonly deleted = new Map<string, Set<number>>();
  /** Who deleted a character once, or one of two copies. Says nothing of whether it is lost. */
  private readonly cut = new Map<string, Set<number>>();
  /** Who has taken one of several copies away, whatever with. */
  private readonly halved = new Map<string, Set<number>>();
  private readonly entries = new Entries();
  private readonly tally = new Tally();
  private readonly typedIn = new Map<string, string>();
  private readonly history = new History();
  private readonly order = new Order();
  private readonly strays = new Strays();
  /** Typed in italics, which no operation here changes. */
  private readonly italic = new Set<string>();
  /** Blocks out of which somebody took italic text. */
  private readonly torn = new Set<string>();
  /** Descriptions of images, and those of them that nobody has moved with their image. */
  private readonly alts = new Set<string>();
  private readonly loose = new Set<string>();
  /** Page links that somebody has torn where they were an address, in code. They come and go whole. */
  private readonly tornLinks = new Set<string>();
  private readonly links = new Set<string>();

  /** The page as everybody finds it. */
  begin(text: string): void {
    this.add(text, -1);
    this.tally.begin(text);
  }

  add(text: string, author: number): void {
    for (const [char] of text.matchAll(TRACKED)) {
      this.author.set(char, author);
    }
  }

  /** Somebody gets a change of somebody else. */
  look({ editor, doc, index }: Client, receive: () => void): void {
    const isOwn = (char: string) => this.author.get(char) === index;
    this.history.recordRepair(bodyOf(doc), isOwn, receive);
    const view = readView(editor.state.doc);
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
    const page = countCharacters(client.editor.state.doc);
    this.order.learn(before);
    const allowed = this.entries.observe(client, name, () =>
      this.history.record(bodyOf(client.doc), name, act),
    );
    // An image goes with one Backspace, and is not text.
    const mayTake = (char: string) =>
      allowed ? allowed.takes.has(char) : DELETING.has(name) || this.alts.has(char);
    const now = countCharacters(client.editor.state.doc);
    this.tally.observe(page, now, mayTake);
    if (name === "typeAgain") {
      const { $from } = client.editor.state.selection;
      const line = $from.depth > 0 ? idOf($from.node(1)) : null;
      this.tally.typed(page, now, client.index, line === null ? "" : originalId(line));
    }
    for (const [char, image] of imagesByAlt(client.doc)) {
      const old = images.get(char);
      if (old && old !== image) this.loose.delete(char);
    }
    const after = readView(client.editor.state.doc);
    this.order.accept(after);
    this.order.learn(after);
    this.order.forgive(after);
    this.learn(before, after);
    this.strays.accept(before, after);
    if (TYPING.has(name)) {
      const isNew = (char: string) => !before.has(char);
      this.strays.learn(after, new Set([...after.keys()].filter(isNew)));
    }
    this.forgetTorn(before, after, name);
    this.forgetMarks(after);
    return [
      ...this.taken(client.index, before, after, mayTake),
      ...(allowed ? this.reverted(client.index, before, after, allowed) : []),
    ];
  }

  /** Notes what went away, and returns what must not. */
  private taken(
    person: number,
    before: View,
    after: View,
    mayTake: (char: string) => boolean,
  ): string[] {
    const wrong: string[] = [];
    for (const [char, places] of before) {
      const left = after.get(char)?.length ?? 0;
      if (left >= places.length) continue;
      if (left > 0) this.noteHalved(char, person);
      if (mayTake(char)) this.noteCut(char, person, places);
      if (left > 0) continue;
      if (mayTake(char)) this.noteDeleted(char, person);
      else if (!this.goesAlong(char)) wrong.push(`took ${char}`);
    }
    return wrong;
  }

  /** The description of a picture goes with that, whoever wrote it, and a torn page link with its rest. */
  private goesAlong(char: string): boolean {
    if (this.alts.has(char)) this.loose.add(char);
    return this.alts.has(char) || this.tornLinks.has(char);
  }

  private noteCut(char: string, person: number, places: readonly Sighting[]): void {
    this.cut.set(char, (this.cut.get(char) ?? new Set()).add(person));
    if (this.links.has(char) && !places.some(({ isLink }) => isLink)) this.tornLinks.add(char);
  }

  private noteHalved(char: string, person: number): void {
    this.halved.set(char, (this.halved.get(char) ?? new Set()).add(person));
  }

  private noteDeleted(char: string, person: number): void {
    this.deleted.set(char, (this.deleted.get(char) ?? new Set()).add(person));
  }

  /** Notes what an undo or a redo has done, and returns what was to stay away. */
  private reverted(
    person: number,
    before: View,
    after: View,
    { takes, brings }: Allowed,
  ): string[] {
    for (const char of takes) {
      const [old, left] = [before.get(char)?.length ?? 0, after.get(char)?.length ?? 0];
      if (left < old) this.noteDeleted(char, person);
    }
    const back = [...after.keys()].filter((char) => !before.has(char));
    for (const char of back) if (brings.has(char)) this.deleted.get(char)?.delete(person);
    // A picture comes back with what it said then, next to the one that somebody has described since.
    const wrong = back.filter((char) => !brings.has(char) && !this.alts.has(char));
    return wrong.filter((char) => !this.tornLinks.has(char)).map((char) => `brought back ${char}`);
  }

  private learn(before: View, after: View): void {
    for (const [char, [place]] of after) {
      if (!place) continue;
      if (before.has(char)) {
        if (!place.isItalic) this.italic.delete(char);
        continue;
      }
      this.typedIn.set(char, place.block);
      if (place.isLink) this.links.add(char);
      if (place.isItalic) this.italic.add(char);
      if (place.isAlt) {
        this.alts.add(char);
        this.loose.add(char);
      }
    }
  }

  /**
   * Why a character may be missing although nobody deleted it. What somebody writes about an
   * image is an attribute of the block, and a page link only its author's page can put back.
   */
  private excuseFor(char: string, { links }: Excused): string | null {
    if (this.loose.has(char)) return "description of an image";
    return links.includes(char) ? "page link of a page that is closed" : null;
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
   * an undo with what it restores. What somebody else types there meanwhile follows it as a whole, for which
   * `Strays` looks, and can change places with what others have typed there. The page link itself stands beside the text and not in it, so its place is among other
   * links and whole texts. And two people may each put back their own text at the same place.
   */
  private scrambled(view: View): string[] {
    // Between letters that other lines have as well, a place cannot be found again.
    if (!this.tally.isEmpty) return [];
    const wasRewritten = (char: string) =>
      REWRITING.some((name) => this.history.wasCopiedBy(char, name));
    return this.order.scrambled(view).flatMap(([first, second]) => {
      if ([first, second].some((char) => onlyPlace(view, char)?.isLink)) return [];
      // It came back in somebody else's copy. Its neighbours knew it as gone.
      if ([first, second].some((char) => this.cut.has(char))) return [];
      const authors = [this.author.get(first), this.author.get(second)];
      const isShared =
        (!authors.includes(-1) && authors[0] !== authors[1]) ||
        this.history.werePutBackApart(first, second);
      return isShared || wasRewritten(first) !== wasRewritten(second) ? [] : [first + second];
    });
  }

  /** What was typed in italics and has none any more. */
  private unmarked(view: View, { plain }: Excused): string[] {
    return [...this.italic].filter((char) => {
      const place = onlyPlace(view, char);
      if (this.torn.has(this.typedIn.get(char) ?? "")) return false;
      return place && !place.isItalic && !place.isCode && !plain.includes(char);
    });
  }

  /**
   * Two people who see a text twice can each take one away at once, one of them with an undo. The guard
   * leaves one, if it knows that they are the same. A page that was opened since does not.
   */
  private whyLost(char: string): string {
    const people = new Set([...(this.cut.get(char) ?? []), ...(this.halved.get(char) ?? [])]);
    return people.size > 1 ? "two people each took a copy away" : this.history.whyLost(char);
  }

  judge(client: Client, known: Excused): Verdict {
    const view = readView(client.editor.state.doc);
    const lost = this.tally.lost(client);
    const duplicated = new Map<string, string>();
    const excused = [...this.tornLinks].map(() => "page link of which a part was deleted");
    for (const char of this.author.keys()) {
      const count = view.get(char)?.length ?? 0;
      if (count === 0 && !this.deleted.get(char)?.size) {
        const why = this.excuseFor(char, known);
        if (why === null) lost.set(char, this.whyLost(char));
        else excused.push(why);
      }
      // Everybody sees it, whoever had deleted it.
      if (count > 0) this.deleted.delete(char);
      if (count > 1) duplicated.set(char, this.history.whyDuplicated(char));
    }
    const unmarked = this.unmarked(view, known);
    return {
      lost,
      duplicated,
      excused,
      unmarked,
      scrambled: this.scrambled(view),
      ...this.strays.find(view),
    };
  }
}

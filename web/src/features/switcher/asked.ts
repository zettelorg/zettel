import { limits } from "@/api/limits";
import {
  nothingKnown,
  parseShorthand,
  withChips,
  worthAsking,
  type Chip,
  type Known,
  type OpenFilter,
  type PickerKind,
  type TextQuestion,
  type Unread,
} from "@/features/search";

import { readText, type Typed } from "./actions";

/**
 * What is asked: the text in the box, the filters, and the filter that is being typed. It knows
 * nothing of rows, clocks or listeners. The model asks it what to look for, and tells it what
 * the person did.
 */
export class Asked {
  #known: Known = nothingKnown;
  /** Where the caret was last, to read the box again by. */
  #at = 0;
  /** What the box holds. */
  box = "";
  /** The same without the filter that is being typed: what is looked for. */
  words = "";
  /** The filter that is being typed, where the caret is. */
  open: OpenFilter | null = null;
  /** The filters, in the order they were chosen. */
  chips: readonly Chip[] = [];
  /** The filters that were written out and not understood. They are searched as words. */
  unread: readonly Unread[] = [];
  /** The kinds of filters that name something of a list which is not there yet. */
  pending: readonly PickerKind[] = [];
  /**
   * Where the caret belongs when the box was changed by something other than the typing itself,
   * as when a filter left it. `null` leaves the caret where the browser has it.
   */
  caret: number | null = null;

  /** What the filters can name. `true` when what is in the box reads differently with it. */
  relearn(known: Known): boolean {
    this.#known = known;
    const before = JSON.stringify([this.box, this.chips, this.unread, this.pending, this.open]);
    this.read(this.box, this.#at);
    return before !== JSON.stringify([this.box, this.chips, this.unread, this.pending, this.open]);
  }

  /**
   * The box holds `text` now, with the caret at `caret`. A filter that is written out in it
   * becomes a chip and leaves the text. The one the caret is in stays, as the one being typed.
   * After a `>` the words are for actions, and nothing in them is a filter.
   */
  read(text: string, caret: number = text.length): void {
    const plain = { box: text, text, chips: [], open: null, unread: [], pending: [], caret };
    const { lookup } = this.#known;
    const read = readText(text).only === "actions" ? plain : parseShorthand(text, lookup, caret);
    // Where a filter was taken out at the start, the space that stood after it goes with it.
    const lead = read.chips.length > 0 ? read.box.length - read.box.trimStart().length : 0;
    this.box = read.box.slice(lead);
    this.words = lead > 0 ? read.text.trimStart() : read.text;
    this.open = read.open === null ? null : { ...read.open, at: read.open.at - lead };
    this.chips = withChips(this.chips, read.chips).slice(0, limits.search_filters);
    this.unread = read.unread;
    this.pending = read.pending;
    this.#at = Math.max(0, read.caret - lead);
    this.caret = this.box === text ? null : this.#at;
  }

  /** The box holds `text`, put there by something other than typing: the caret goes to `caret`. */
  #put(text: string, caret: number): void {
    this.read(text, caret);
    this.caret = this.#at;
  }

  /** The box without the filter that is being typed, and where that filter stood. */
  #withoutOpen(): { text: string; at: number } {
    if (this.open === null) return { text: this.box, at: this.#at };
    const before = this.box.slice(0, this.open.at);
    const after = this.box.slice(this.open.at + this.open.raw.length);
    // Of the two spaces around it, one is left.
    const joined = before === "" || /\s$/.test(before) ? after.trimStart() : after;
    return { text: before + joined, at: before.length };
  }

  /** Adds a filter: one of the choices for the one being typed, or one that a button stands for. */
  addChip(chip: Chip): void {
    // Reading the box again keeps no more than the server takes.
    this.chips = withChips(this.chips, [chip]);
    const { text, at } = this.#withoutOpen();
    this.#put(text, at);
  }

  removeChip(key: string): void {
    this.chips = this.chips.filter((chip) => chip.key !== key);
  }

  /** Takes the filter that was chosen last away. `false` when there is none. */
  removeLastChip(): boolean {
    const last = this.chips.at(-1);
    if (last !== undefined) this.removeChip(last.key);
    return last !== undefined;
  }

  clearChips(): void {
    this.chips = [];
  }

  /** Begins a filter of this kind at the end of the text, as if its name had been typed. */
  startFilter(kind: PickerKind): void {
    const { text } = this.#withoutOpen();
    const begun = `${text === "" || /\s$/.test(text) ? text : `${text} `}${kind}:`;
    this.#put(begun, begun.length);
  }

  /** Takes back the filter that is being typed, and nothing else. `false` when there is none. */
  cancelOpen(): boolean {
    if (this.open === null) return false;
    const { text, at } = this.#withoutOpen();
    this.#put(text, at);
    return true;
  }

  /** What is looked for: words for titles and text, or after a `>` words for actions. */
  typed(): Typed {
    return readText(this.words);
  }

  /**
   * Something that belongs to what was typed is not there yet: the list that a written filter
   * names, or the one that the filter being typed chooses from. Until it is, nothing is asked,
   * and nothing on screen is the answer.
   */
  waits(): boolean {
    const open = this.open !== null && this.#known.state(this.open.kind) === "loading";
    return this.pending.length > 0 || open;
  }

  /** Whether this browser's own index of titles is asked: it knows no filters. */
  local(): boolean {
    return this.typed().only === "pages" && this.open === null && this.chips.length === 0;
  }

  /**
   * What the server is asked, or `null` when it is asked nothing. A space at the end of the text
   * is no new question: the next letter is.
   */
  question(): TextQuestion | null {
    if (this.open !== null || this.waits() || this.typed().only !== "pages") return null;
    const question = {
      text: this.words.trimEnd(),
      filters: this.chips.map(({ filter }) => filter),
    };
    return worthAsking(question) ? question : null;
  }

  /** The switcher was closed: the next opening starts empty. */
  close(): void {
    this.chips = [];
    this.read("", 0);
  }
}

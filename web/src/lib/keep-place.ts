/** How many blocks are remembered, for when the first of them is deleted or drawn anew. */
const REMEMBERED = 6;

/** A block that is in the window, and how far below the upper edge of what scrolls it begins. */
interface Seen {
  block: Element;
  at: number;
}

const topOf = (element: Element): number => element.getBoundingClientRect().top;
/** A block in a closed toggle is drawn nowhere. */
const isDrawn = (element: Element): boolean => element.getClientRects().length > 0;

/** The element around the text that scrolls it, or could if the text were longer. */
function scrollerAround(text: HTMLElement): HTMLElement | null {
  for (let around = text.parentElement; around; around = around.parentElement) {
    const { overflowY } = getComputedStyle(around);
    if (overflowY === "auto" || overflowY === "scroll") return around;
  }
  return null;
}

/** The index of the first block that begins at that height or below it. The blocks stand one below the other. */
function firstFrom(blocks: HTMLCollection, height: number): number {
  let [low, high] = [0, blocks.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    let at = middle;
    let block = blocks[at];
    while (block && at < high && !isDrawn(block)) block = blocks[(at += 1)];
    if (!block || at === high || topOf(block) >= height) high = middle;
    else low = at + 1;
  }
  return low;
}

/** What is in the window of the text, or nothing while its beginning is: then it grows downwards, as anybody expects. */
function seenOf(text: Element, scroller: Element): Seen[] {
  const top = topOf(scroller);
  const first = [...text.children].find(isDrawn);
  if (first === undefined || topOf(first) >= top) return [];
  const blocks = text.children;
  const seen: Seen[] = [];
  const from = firstFrom(blocks, top);
  for (let at = from; at < blocks.length && seen.length < REMEMBERED; at += 1) {
    const block = blocks[at];
    if (block !== undefined && isDrawn(block)) seen.push({ block, at: topOf(block) - top });
  }
  return seen;
}

/** Scrolls by that, and answers with by how much it was: a browser scrolls by whole pixels of the screen. */
function scrollBy(scroller: Element, by: number): number {
  const before = scroller.scrollTop;
  scroller.scrollTop = before + by;
  // Safari leaves out what is less than a pixel, also where it is nearly one.
  if (Math.abs(before + by - scroller.scrollTop) > 0.5)
    scroller.scrollTop = Math.round(before + by);
  return scroller.scrollTop - before;
}

/**
 * **What somebody reads stays where it is when what is above it changes its size**: a picture that arrives late, lines that
 * are longer because a panel has closed beside them, what somebody else writes there. Safari does nothing of it by itself. The
 * others hold on to the first block that they see a part of, and when that one becomes lower itself, everything below it
 * moves. So they are told to leave that alone for as long as the
 * beginning of the text is out of sight, and this holds the first block that begins in the window.
 *
 * It looks where the blocks are whenever the page is scrolled, and puts them back there when a size has changed, before
 * that is drawn.
 */
export class PlaceKeeper {
  readonly #text: HTMLElement;
  readonly #sizes: ResizeObserver;
  #scroller: HTMLElement | null = null;
  #seen: Seen[] = [];
  /** How far the page was scrolled when that was so. */
  #scrolled = 0;

  constructor(text: HTMLElement) {
    this.#text = text;
    this.#sizes = new ResizeObserver(() => this.#onSize());
    this.#sizes.observe(text);
    document.addEventListener("scroll", this.#onScroll, true);
  }

  /** Somebody asked to be shown another place of the text, with what they have just changed: that is where they are. */
  letGo(): void {
    this.#seen = [];
  }

  stop(): void {
    this.#scroller?.style.removeProperty("overflow-anchor");
    this.#sizes.disconnect();
    document.removeEventListener("scroll", this.#onScroll, true);
  }

  #onSize(): void {
    this.#scroller ??= this.#begin();
    if (this.#scroller) this.#putBack(this.#scroller);
  }

  /** The text is made before it is put into the page. It has a size once it is there. */
  #begin(): HTMLElement | null {
    const scroller = scrollerAround(this.#text);
    if (scroller === null) return null;
    for (let at = this.#text.parentElement; at; at = at.parentElement) {
      this.#sizes.observe(at);
      if (at === scroller) break;
    }
    return scroller;
  }

  readonly #onScroll = ({ target }: Event): void => {
    const scroller = this.#scroller;
    if (scroller === null || target !== scroller) return;
    // Further than what is seen: somebody was led elsewhere, and what was here is no place of theirs any more.
    const isFar = Math.abs(scroller.scrollTop - this.#scrolled) > scroller.clientHeight;
    if (isFar) this.#look(scroller);
    else this.#putBack(scroller);
  };

  /** `rest` is by how much less than a pixel the blocks are off: many of them would add up. */
  #look(scroller: HTMLElement, rest = 0): void {
    this.#seen = seenOf(this.#text, scroller).map(({ block, at }) => ({ block, at: at - rest }));
    this.#scrolled = scroller.scrollTop;
    const holds = this.#seen.length > 0;
    scroller.style.setProperty("overflow-anchor", holds ? "none" : null);
  }

  /** By how much the first block that is still there has moved in the text. */
  #moved(scroller: HTMLElement): number {
    const kept = this.#seen.find(({ block }) => this.#text.contains(block) && isDrawn(block));
    if (kept === undefined) return 0;
    const at = topOf(kept.block) - topOf(scroller);
    return at + scroller.scrollTop - kept.at - this.#scrolled;
  }

  /** Takes that back, and leaves by how much somebody has scrolled meanwhile. */
  #putBack(scroller: HTMLElement): void {
    const by = this.#moved(scroller);
    const rest = by === 0 ? 0 : by - scrollBy(scroller, by);
    this.#look(scroller, Math.abs(rest) < 1 ? rest : 0);
  }
}

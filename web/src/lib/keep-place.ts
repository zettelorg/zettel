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

/** The next block that is drawn from there on, downwards or upwards. */
function nextDrawn(blocks: HTMLCollection, from: number, step: 1 | -1) {
  for (let at = from; ; at += step) {
    const block = blocks[at];
    if (block === undefined) return null;
    if (isDrawn(block)) return { block, at };
  }
}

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
  const blocks = text.children;
  const first = nextDrawn(blocks, 0, 1);
  if (first === null || topOf(first.block) >= top) return [];
  const seen: Seen[] = [];
  let from = firstFrom(blocks, top);
  // One block can fill the window, or be the last: then it is that one.
  const begins = nextDrawn(blocks, from, 1);
  const isBelow = begins === null || topOf(begins.block) >= top + scroller.clientHeight;
  if (isBelow) from = nextDrawn(blocks, from - 1, -1)?.at ?? from;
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
 * moves. So they are told to leave that alone for as long as the beginning of
 * the text is out of sight, and this holds the first block that begins in the window.
 *
 * It looks where the blocks are whenever the page is scrolled, and puts them back there when a size has changed, before
 * that is drawn.
 */
export class PlaceKeeper {
  readonly #text: HTMLElement;
  readonly #sizes: ResizeObserver;
  #scroller: HTMLElement | null = null;
  #seen: Seen[] = [];
  /** How far the page was scrolled when that was so. Only `#hold` writes the two. */
  #scrolled = 0;

  constructor(text: HTMLElement) {
    this.#text = text;
    this.#sizes = new ResizeObserver(() => this.#onSize());
    this.#sizes.observe(text);
    document.addEventListener("scroll", this.#onScroll, true);
  }

  /**
   * Somebody asked for the view to move, with a key or with what they have just changed, and it moves before this turn
   * ends: that is their place from then on. The one before is kept until then, so there is no moment without one.
   */
  isLed(): void {
    queueMicrotask(() => {
      if (this.#scroller) this.#look(this.#scroller);
    });
  }

  stop(): void {
    if (this.#scroller) this.#hold(this.#scroller, []);
    this.#scroller = null;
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
    const isFar = Math.abs(this.#scrolledSince(scroller)) > scroller.clientHeight;
    if (isFar) this.#look(scroller);
    else this.#putBack(scroller);
  };

  /** `rest` is by how much less than a pixel the blocks are off: many of them would add up. */
  #look(scroller: HTMLElement, rest = 0): void {
    const seen = seenOf(this.#text, scroller).map(({ block, at }) => ({ block, at: at - rest }));
    this.#hold(scroller, seen);
  }

  /**
   * **Either this holds the place or the browser does.** Nothing else writes what is held, and the browser is told in the
   * same breath: it is off only while there is something here.
   */
  #hold(scroller: HTMLElement, seen: Seen[]): void {
    this.#seen = seen;
    this.#scrolled = scroller.scrollTop;
    scroller.style.setProperty("overflow-anchor", seen.length > 0 ? "none" : null);
  }

  /**
   * How far somebody has scrolled since. A page that has become too short to be scrolled as far as it was is scrolled back
   * by the browser, and that was nobody.
   */
  #scrolledSince(scroller: HTMLElement): number {
    const isCut = this.#scrolled > scroller.scrollHeight - scroller.clientHeight;
    return isCut ? 0 : scroller.scrollTop - this.#scrolled;
  }

  /** By how much the first block that is still there has moved in the text. */
  #moved(scroller: HTMLElement): number {
    const kept = this.#seen.find(({ block }) => this.#text.contains(block) && isDrawn(block));
    if (kept === undefined) return 0;
    const off = topOf(kept.block) - topOf(scroller) - kept.at;
    return off + this.#scrolledSince(scroller);
  }

  /** Takes that back, and leaves by how much somebody has scrolled meanwhile. */
  #putBack(scroller: HTMLElement): void {
    const by = this.#moved(scroller);
    const rest = by === 0 ? 0 : by - scrollBy(scroller, by);
    this.#look(scroller, Math.abs(rest) < 1 ? rest : 0);
  }
}

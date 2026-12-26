import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";

/** ProseMirror reads the finished word a moment after the event. */
const AFTER_END = 50;

/** Somebody can leave a word unfinished, and has to see what others write all the same. */
export const LONGEST_WAIT = 5000;

type Act = () => void;

/**
 * Keeps changes of others back while somebody composes a word with an input method. If such a change
 * rewrites the block, the browser ends the composition, and the unfinished reading stays as text.
 */
export class CompositionGate {
  private waiting: Act[] = [];
  private isComposing = false;
  /** When it opens in any case. */
  private latest = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;

  /**
   * Calls back now, or when the word is finished, in the order of the calls. Everything that goes
   * with a change belongs in there, such as noting that it has arrived.
   */
  whenIdle(act: Act): void {
    if (this.isComposing || this.waiting.length > 0) this.waiting.push(act);
    else act();
  }

  begin(): void {
    if (!this.isComposing) this.latest = Date.now() + LONGEST_WAIT;
    this.isComposing = true;
    this.openAfter(LONGEST_WAIT);
  }

  end(): void {
    if (!this.isComposing) return;
    this.openAfter(AFTER_END);
  }

  /** The editor goes away, and the end of the word with it. */
  close(): void {
    clearTimeout(this.timer);
    this.open();
  }

  private openAfter(delay: number): void {
    clearTimeout(this.timer);
    const longest = Math.max(this.latest - Date.now(), 0);
    this.timer = setTimeout(() => this.open(), Math.min(delay, longest));
  }

  private open(): void {
    this.isComposing = false;
    try {
      for (let act = this.waiting.shift(); act; act = this.waiting.shift()) act();
    } finally {
      // One that fails must not keep the others from arriving.
      if (this.waiting.length > 0) this.openAfter(0);
    }
  }
}

export const Composition = Extension.create<{ gate: CompositionGate | null }>({
  name: "composition",
  addOptions: () => ({ gate: null }),
  addProseMirrorPlugins() {
    const { gate } = this.options;
    return [
      new Plugin({
        props: {
          handleDOMEvents: {
            compositionstart: () => gate?.begin(),
            compositionend: () => gate?.end(),
          },
        },
      }),
    ];
  },
  onDestroy() {
    this.options.gate?.close();
  },
});

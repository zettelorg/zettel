import { keepFocus } from "./keepFocus";
import { readSaid, type Said } from "./said";

/**
 * The server sends the same empty pages to everybody, locked by their own headers
 * (`crates/server/src/sandbox`). The source is handed to one of them here. In the second no script of
 * the source runs, whatever is in it, and nothing in it opens a connection.
 */
const RUNS = "/sandbox/html";
const STILL = "/sandbox/still";

export const FRAME_TITLE = "What the HTML shows";

/**
 * So many messages of a source are let pass, from when it is shown to when it is ended. It has
 * nothing to say to the page around it: what stands in the frame for us says it over a line of its
 * own. Each costs the page time before anybody can look at it, so they are few, whenever they come.
 */
export const MOST_STRAYS = 20;

/**
 * So much is said on the line of ours within a second, at most. The empty page says how high it is
 * once for each picture that the frame draws, and little else.
 */
export const MOST_SAID = 300;

/** How long after a frame has loaded something else than the empty page is taken for a failure. */
const PATIENCE = 2000;

export type FrameNews =
  /** The source stands there. `waits`: it has scripts, and they do not run. */
  | { is: "drawn"; waits: boolean }
  /** What it shows is so high. */
  | { is: "height"; height: number }
  /** The reader has gone out of it. `byKey`: by the key for that, so they go on in the text. */
  | { is: "left"; byKey: boolean }
  /** It said more than anybody has to, or took the keyboard, and is gone. */
  | { is: "ended"; why: "flooded" | "greedy" }
  /** The empty page did not come. */
  | { is: "lost" };

export interface FrameSource {
  html: string;
  /** Whether its scripts run. */
  runs: boolean;
  libraries: readonly string[];
}

function element({ runs }: FrameSource): HTMLIFrameElement {
  const frame = document.createElement("iframe");
  // The headers of both pages say the same. Nothing may ever be added here.
  frame.setAttribute("sandbox", "allow-scripts");
  frame.referrerPolicy = "no-referrer";
  frame.title = FRAME_TITLE;
  frame.className = "blk-html-frame";
  frame.src = runs ? RUNS : STILL;
  // The Tab key goes from the button over it to what comes after it. A script minds nothing of this.
  frame.inert = true;
  return frame;
}

/** A frame that shows a source, from when it is put into the page to when it is taken away. */
export class Frame {
  readonly element: HTMLIFrameElement;
  private readonly source: FrameSource;
  private readonly tell: (news: FrameNews) => void;
  private readonly letGo: () => void;
  private readonly line = new MessageChannel();
  private isReady = false;
  private isDrawn = false;
  private isIn = false;
  private strays = 0;
  /** How much was said on the line since when. */
  private said = { since: 0, count: 0 };
  private height: number | null = null;
  private asked = 0;
  private patience: ReturnType<typeof setTimeout> | undefined;

  constructor(room: HTMLElement, source: FrameSource, tell: (news: FrameNews) => void) {
    this.source = source;
    this.element = element(source);
    this.tell = tell;
    this.letGo = keepFocus(
      this.element,
      () => this.isIn,
      () => this.end("greedy"),
    );
    this.element.addEventListener("load", () => this.loaded());
    this.line.port1.onmessage = ({ data }: MessageEvent<unknown>) => this.heed(readSaid(data));
    window.addEventListener("message", this.hear);
    document.addEventListener("focusin", this.onElsewhere);
    document.addEventListener("pointerdown", this.onElsewhere, true);
    document.addEventListener("visibilitychange", this.onHidden);
    room.append(this.element);
  }

  /** The first message is the empty page's. What is in any other is never looked at. */
  private readonly hear = ({ source }: MessageEvent<unknown>): void => {
    if (source !== this.element.contentWindow) return;
    if (!this.isReady) this.give();
    else if (++this.strays > MOST_STRAYS) this.end("flooded");
  };

  private give(): void {
    this.isReady = true;
    clearTimeout(this.patience);
    // Its origin is one that has no name. Only our own pages can be in the frame: the policy of the
    // app allows no other.
    this.element.contentWindow?.postMessage(this.source, "*", [this.line.port2]);
  }

  /**
   * Something came over the line of ours. No source can reach that line, and it is counted all the
   * same: what the empty page would not say, or not so often, ends the block.
   */
  private heed(said: Said | null): void {
    if (said === null || this.isTooMuch() || (said.is === "drawn" && this.isDrawn)) {
      this.end("flooded");
      return;
    }
    switch (said.is) {
      case "drawn":
        this.isDrawn = true;
        this.tell({ is: "drawn", waits: said.hasScript });
        return;
      case "height":
        this.height = said.height;
        if (this.asked === 0) this.asked = requestAnimationFrame(this.pass);
        return;
      case "leave":
        this.leave(true);
    }
  }

  private isTooMuch(): boolean {
    const now = performance.now();
    if (now - this.said.since >= 1000) this.said = { since: now, count: 0 };
    return ++this.said.count > MOST_SAID;
  }

  private readonly pass = (): void => {
    const { height } = this;
    this.asked = 0;
    this.height = null;
    if (height !== null) this.tell({ is: "height", height });
  };

  private loaded(): void {
    if (this.isReady) return;
    this.patience = setTimeout(() => this.tell({ is: "lost" }), PATIENCE);
  }

  /** The reader has pressed the button over it: what they type goes into it from now on. */
  enter(): void {
    this.isIn = true;
    this.element.inert = false;
    this.line.port1.postMessage({ isIn: true });
    this.element.focus({ preventScroll: true });
    // Firefox lets go of it again when that button was pressed by a key, and goes while the key is down.
    requestAnimationFrame(() => {
      if (this.isIn && document.activeElement !== this.element) {
        this.element.focus({ preventScroll: true });
      }
    });
  }

  private leave(byKey: boolean): void {
    if (!this.isIn) return;
    this.isIn = false;
    this.line.port1.postMessage({ isIn: false });
    this.element.blur();
    this.element.inert = true;
    this.tell({ is: "left", byKey });
  }

  private readonly onElsewhere = ({ target }: Event): void => {
    if (target !== this.element) this.leave(false);
  };

  private readonly onHidden = (): void => {
    if (document.visibilityState === "hidden") this.leave(false);
  };

  private end(why: "flooded" | "greedy"): void {
    this.close();
    this.tell({ is: "ended", why });
  }

  close(): void {
    this.leave(true);
    window.removeEventListener("message", this.hear);
    document.removeEventListener("focusin", this.onElsewhere);
    document.removeEventListener("pointerdown", this.onElsewhere, true);
    document.removeEventListener("visibilitychange", this.onHidden);
    cancelAnimationFrame(this.asked);
    clearTimeout(this.patience);
    this.line.port1.close();
    this.letGo();
    this.element.remove();
  }
}

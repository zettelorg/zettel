import { focusStill } from "../../../lib/focus";
import { readSaid } from "./said";

/**
 * The server sends the same empty page to everybody, locked by its own headers
 * (`crates/server/src/sandbox`): no script of a source runs in it, whatever is in the source, and
 * nothing in it opens a connection. The source is handed to it here.
 */
const STILL = "/sandbox/still";

export const FRAME_TITLE = "What the HTML shows";

/** How long after a frame has loaded something else than the empty page is taken for a failure. */
const PATIENCE = 2000;

export type FrameNews =
  /** The source stands there. `hasScript`: it has scripts, which do not run. */
  | { is: "drawn"; hasScript: boolean }
  /** What it shows is so high. */
  | { is: "height"; height: number }
  /** The reader has gone out of it. `byKey`: by the key for that, so they go on in the text. */
  | { is: "left"; byKey: boolean }
  /** The empty page did not come. */
  | { is: "lost" };

function element(): HTMLIFrameElement {
  const frame = document.createElement("iframe");
  // The header of the page says the same. Nothing may ever be added here.
  frame.setAttribute("sandbox", "allow-scripts");
  frame.referrerPolicy = "no-referrer";
  frame.title = FRAME_TITLE;
  frame.className = "blk-html-frame";
  frame.src = STILL;
  // The keyboard is the reader's. Until they press the button of ours that lies over it, the frame
  // takes no press, no Tab and no keyboard: nothing in it runs, so nothing in it asks for one.
  frame.inert = true;
  return frame;
}

/** A frame that shows a source, from when it is put into the page to when it is taken away. */
export class Frame {
  readonly element = element();
  private readonly html: string;
  private readonly tell: (news: FrameNews) => void;
  private isGiven = false;
  private isIn = false;
  private height: number | null = null;
  private asked = 0;
  private patience: ReturnType<typeof setTimeout> | undefined;

  constructor(room: HTMLElement, html: string, tell: (news: FrameNews) => void) {
    this.html = html;
    this.tell = tell;
    this.element.addEventListener("load", () => this.loaded());
    window.addEventListener("message", this.hear);
    document.addEventListener("focusin", this.onElsewhere);
    document.addEventListener("pointerdown", this.onElsewhere, true);
    document.addEventListener("visibilitychange", this.onHidden);
    room.append(this.element);
  }

  /**
   * Only the window of this frame is heard, and of what it says only the four things that the empty
   * page says. Everything else is dropped.
   */
  private readonly hear = ({ source, data }: MessageEvent<unknown>): void => {
    if (source !== this.element.contentWindow) return;
    const said = readSaid(data);
    switch (said?.is) {
      case undefined:
        return;
      case "ready":
        this.give();
        return;
      case "drawn":
        this.tell({ is: "drawn", hasScript: said.hasScript });
        return;
      case "height":
        this.height = said.height;
        if (this.asked === 0) this.asked = requestAnimationFrame(this.pass);
        return;
      case "leave":
        this.leave(true);
    }
  };

  /** The one thing that is said to the frame, once. */
  private give(): void {
    if (this.isGiven) return;
    this.isGiven = true;
    clearTimeout(this.patience);
    // Its origin is one that has no name. Only the empty page can be in the frame: the policy of the
    // app allows no other address there.
    this.element.contentWindow?.postMessage({ html: this.html }, "*");
  }

  /** A frame says how high it is as often as it is drawn. The page takes one for each of its own pictures. */
  private readonly pass = (): void => {
    const { height } = this;
    this.asked = 0;
    this.height = null;
    if (height !== null) this.tell({ is: "height", height });
  };

  private loaded(): void {
    if (this.isGiven) return;
    this.patience = setTimeout(() => this.tell({ is: "lost" }), PATIENCE);
  }

  /** The reader has pressed the button over it: what they type goes into it from now on. */
  enter(): void {
    this.isIn = true;
    this.element.inert = false;
    focusStill(this.element);
    // Firefox lets go of it again when that button was pressed by a key, and goes while the key is down.
    requestAnimationFrame(() => {
      if (this.isIn && document.activeElement !== this.element) {
        focusStill(this.element);
      }
    });
  }

  private leave(byKey: boolean): void {
    if (!this.isIn) return;
    this.isIn = false;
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

  close(): void {
    this.leave(true);
    window.removeEventListener("message", this.hear);
    document.removeEventListener("focusin", this.onElsewhere);
    document.removeEventListener("pointerdown", this.onElsewhere, true);
    document.removeEventListener("visibilitychange", this.onHidden);
    cancelAnimationFrame(this.asked);
    clearTimeout(this.patience);
    this.element.remove();
  }
}

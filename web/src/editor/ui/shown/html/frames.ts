import type { Source, Yes } from "./agreed";
import { Frame, type FrameNews } from "./frame";
import { librariesFor } from "./libraries";
import { begins } from "./running";

/** How a source is shown: still, or with its scripts, by the yes that lets them run. */
export interface Showing {
  html: string;
  /** `null` for a block without a name, of which nothing is noted. */
  source: Source | null;
  by: Yes | null;
}

/** A frame, and what takes away the note that its scripts run. */
interface Standing {
  frame: Frame;
  ends: () => void;
}

function close(standing: Standing | null): void {
  standing?.frame.close();
  standing?.ends();
}

/**
 * The frames of one block: the one that is shown, and behind it the next one until that stands, so
 * nothing flickers while people type.
 */
export class Frames {
  private readonly tell: (news: FrameNews, showing: Showing) => void;
  private shown: Standing | null = null;
  private next: Standing | null = null;
  private asked = 0;

  constructor(tell: (news: FrameNews, showing: Showing) => void) {
    this.tell = tell;
  }

  /** Shows a source in place of the last one. */
  async show(room: HTMLElement, showing: Showing): Promise<void> {
    const { html, source, by } = showing;
    const turn = ++this.asked;
    const libraries = by ? await librariesFor(html) : [];
    if (turn !== this.asked) return;
    close(this.next);
    // Noted before a script of it can run.
    const ends = by ? begins(source, by) : () => undefined;
    const frame = new Frame(room, { html, runs: by !== null, libraries }, (news) => {
      if (news.is === "drawn") this.stands(standing);
      // It has taken itself away.
      if (news.is === "ended") ends();
      this.tell(news, showing);
    });
    const standing = { frame, ends };
    this.next = standing;
  }

  private stands(standing: Standing): void {
    if (this.next !== standing) return;
    close(this.shown);
    this.shown = standing;
    this.next = null;
  }

  enter(): void {
    this.shown?.frame.enter();
  }

  /** Nothing runs any more. */
  clear(): void {
    this.asked++;
    close(this.next);
    close(this.shown);
    this.next = null;
    this.shown = null;
  }
}

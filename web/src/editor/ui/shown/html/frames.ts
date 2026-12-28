import { Frame, type FrameNews } from "./frame";
import { librariesFor } from "./libraries";
import { begins, ends } from "./running";

/**
 * The frames of one block: the one that is shown, and behind it the next one until that stands, so
 * nothing flickers while people type.
 */
export class Frames {
  /** What the block is called in this browser, `null` for one without a name. */
  private readonly name: string | null;
  private readonly tell: (news: FrameNews, html: string) => void;
  private shown: Frame | null = null;
  private next: Frame | null = null;
  private asked = 0;

  constructor(name: string | null, tell: (news: FrameNews, html: string) => void) {
    this.name = name;
    this.tell = tell;
  }

  /** Shows a source in place of the last one, with or without its scripts. */
  async show(room: HTMLElement, html: string, runs: boolean): Promise<void> {
    const turn = ++this.asked;
    const libraries = runs ? await librariesFor(html) : [];
    if (turn !== this.asked) return;
    this.next?.close();
    if (runs) begins(this.name);
    const frame = new Frame(room, { html, runs, libraries }, (news) => {
      if (news.is === "drawn") this.stands(frame, runs);
      this.tell(news, html);
    });
    this.next = frame;
  }

  private stands(frame: Frame, runs: boolean): void {
    if (this.next !== frame) return;
    this.shown?.close();
    this.shown = frame;
    this.next = null;
    if (!runs) ends(this.name);
  }

  enter(): void {
    this.shown?.enter();
  }

  /** Nothing runs any more. */
  clear(): void {
    this.asked++;
    this.next?.close();
    this.shown?.close();
    this.next = null;
    this.shown = null;
    ends(this.name);
  }
}

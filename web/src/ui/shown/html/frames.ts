import { Frame, type FrameNews } from "./frame";

/**
 * The frames of one block: the one that is shown, and behind it the next one until that stands, so
 * nothing flickers while people type.
 */
export class Frames {
  private readonly tell: (news: FrameNews, html: string) => void;
  private shown: Frame | null = null;
  private next: Frame | null = null;

  constructor(tell: (news: FrameNews, html: string) => void) {
    this.tell = tell;
  }

  /** Shows a source in place of the last one. */
  show(room: HTMLElement, html: string): void {
    this.next?.close();
    const frame = new Frame(room, html, (news) => {
      if (news.is === "drawn") this.stands(frame);
      this.tell(news, html);
    });
    this.next = frame;
  }

  private stands(frame: Frame): void {
    if (this.next !== frame) return;
    this.shown?.close();
    this.shown = frame;
    this.next = null;
  }

  enter(): void {
    this.shown?.enter();
  }

  clear(): void {
    this.next?.close();
    this.shown?.close();
    this.next = null;
    this.shown = null;
  }
}

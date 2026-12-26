import type * as Y from "yjs";

import { passOn } from "../ui/files/lazy";
import { type Body, destroyBody } from "./document";

/**
 * The document of a page view, and the one before it. A document that is given up stays on screen,
 * read-only, until the new one has its text: without unsent changes nobody then notices more than a
 * caret that jumps.
 */
export class Bodies {
  /** The document that the socket fills, and that typing goes into once its text is there. */
  current: Body;
  /** The document that was given up, on screen until the new one has its text. */
  private former: Body | null = null;
  private isShown = false;
  private isHidden = false;
  private views = 0;
  /** Whether somebody has looked at the page while a document of it had its text. */
  private wasShown = false;
  private readonly make: (former: Y.Doc | null) => Body;

  constructor(make: (former: Y.Doc | null) => Body) {
    this.make = make;
    this.current = make(null);
  }

  /** The document to show, or `null` while there is none with text. */
  get onScreen(): Body | null {
    if (this.isHidden) return null;
    return this.isShown ? this.current : this.former;
  }

  /** Whether a document that was given up is on screen, until the one after it has its text. */
  get isRenewing(): boolean {
    return !this.isHidden && !this.isShown && this.former !== null;
  }

  /**
   * Whether text of the page has been on screen in this tab. It need not be there now: a page view
   * that has just gone has still shown it.
   */
  get wasSeen(): boolean {
    return this.wasShown;
  }

  /** Whether the current document has its text. */
  get hasText(): boolean {
    return this.isShown;
  }

  /** Somebody looks at the page. Call the result when they do no more. */
  attach(): () => void {
    this.views += 1;
    this.wasShown ||= this.isShown;
    this.current.presence.show();
    return () => {
      this.views -= 1;
      if (this.views === 0) this.current.presence.leave();
    };
  }

  /** The current document has its text: it is the one on screen now. */
  ready(): void {
    this.isShown = true;
    this.isHidden = false;
    this.wasShown ||= this.views > 0;
    if (this.former) destroyBody(this.former);
    this.former = null;
  }

  /** Says where this page view is, if somebody looks at it. For when a socket begins to take that. */
  announce(): void {
    if (this.views > 0) this.current.presence.renew();
  }

  /**
   * Replaces the document by an empty one under another client id. Whoever calls this has offered
   * what the old one held and the server lacked. Text that the guard had rescued and not placed yet
   * exists nowhere else, and goes on into the new document.
   */
  renew(): void {
    const old = this.current;
    const held = old.guard.held();
    // Given up twice in a row, the document on screen is still the one that last had its text.
    const shown = this.isShown ? old : this.former;
    this.former = shown;
    this.current = this.make(old.doc);
    if (held.length > 0) this.current.guard.restore(held);
    // A file that is on its way to the old document arrives in the new one.
    passOn(old.doc, this.current.doc);
    if (old === shown) old.presence.leave();
    else destroyBody(old);
    if (this.views > 0) this.current.presence.show();
    this.isShown = false;
  }

  /** Nothing of the page is shown any more. */
  hide(): void {
    this.isHidden = true;
  }

  destroy(): void {
    destroyBody(this.current);
    if (this.former) destroyBody(this.former);
  }
}

import type { PageId } from "@/api/types";

/**
 * Which answer may still be believed. Every request about pages is a ticket from the moment it is
 * sent. Whatever is learned about a page after that, from an event or from a later request, makes
 * the ticket stale for that page: its answer may have been read before the change, and can arrive
 * after it. A stale answer is dropped for that page, and what is already known stays.
 */
export class Ticket {
  readonly #stale = new Set<PageId>();
  #all = false;

  /** Something newer is known about these pages. */
  touch(ids: Iterable<PageId>): void {
    for (const id of ids) this.#stale.add(id);
  }

  /** Something newer is known about every page: the whole tree is being read again. */
  touchAll(): void {
    this.#all = true;
  }

  /** Whether this ticket's answer is still the newest word about `id`. */
  fresh(id: PageId): boolean {
    return !this.#all && !this.#stale.has(id);
  }

  /** The pages its answer must not be believed about. */
  get stale(): ReadonlySet<PageId> {
    return this.#stale;
  }
}

/** The requests that are on their way. */
export class Tickets {
  readonly #open = new Set<Ticket>();

  /** For a request that is sent now. Close it when its answer is there, or will never come. */
  open(): Ticket {
    const ticket = new Ticket();
    this.#open.add(ticket);
    return ticket;
  }

  close(ticket: Ticket): void {
    this.#open.delete(ticket);
  }

  /** Marks every open ticket stale for these pages. */
  touch(ids: readonly PageId[]): void {
    for (const ticket of this.#open) ticket.touch(ids);
  }

  /** Marks every open ticket stale for all pages, but for `except`. */
  touchAll(except: Ticket | null): void {
    for (const ticket of this.#open) if (ticket !== except) ticket.touchAll();
  }
}

import { behaviourOf } from "@/api/errors";
import type { PageId, PageNode } from "@/api/types";

import type { Ticket } from "./sync";

/** One reading of the whole tree that is on its way. */
export interface Loading {
  ticket: Ticket;
  /**
   * Set when something changed that only another reading of the whole tree is sure to include:
   * what that reading is to wait for alongside.
   */
  again: (Promise<unknown> | null)[] | null;
  /** The clock that ends a reading which is still not done a while after something changed. */
  deadline?: ReturnType<typeof setTimeout>;
  stop: AbortController;
}

/**
 * Not when the session or the workspace is gone: that ends the socket too, and `ready` follows
 * the next sign-in.
 */
export function isWorthAnotherTry(error: unknown): boolean {
  const behaviour = behaviourOf(error);
  return behaviour !== "sign_in" && behaviour !== "page";
}

/**
 * The pages of a reading of the whole tree, by id. A page that something newer was heard of while
 * the parts were read (`stale`) stays as it is `known` now, or stays away.
 */
export function readOver(
  known: ReadonlyMap<PageId, PageNode>,
  pages: readonly PageNode[],
  stale: Iterable<PageId>,
): Map<PageId, PageNode> {
  const byId = new Map(pages.map((page) => [page.id, page]));
  for (const id of stale) {
    const now = known.get(id);
    if (now === undefined) byId.delete(id);
    else byId.set(id, now);
  }
  return byId;
}

/** Done when every one of `promises` is. */
export const allOf = (promises: readonly (Promise<unknown> | null)[]) =>
  Promise.all(promises.map((promise) => promise ?? Promise.resolve()));

export const asError = (error: unknown) =>
  error instanceof Error ? error : new Error("request failed");

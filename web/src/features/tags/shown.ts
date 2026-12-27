import type { Tag, TagId } from "@/api/types";

/**
 * The tags of a page while changes to them are on their way: what the server last said, with
 * every change that it has not confirmed laid over it. An answer that is older than a change
 * cannot undo the change on screen that way, and a change that was refused is gone from the
 * screen the moment it is over.
 */

/** One change that is not confirmed. `key` tells it from the others. */
type Change =
  | { key: number; kind: "add"; tag: Tag; provisional: boolean }
  | { key: number; kind: "remove"; id: TagId };

export interface Pending {
  changes: readonly Change[];
  /** The tags in the order they were last shown in, so that none moves when the server sorts. */
  order: readonly TagId[];
}

export const nothingPending: Pending = { changes: [], order: [] };

export type PendingStep =
  /** `provisional`: the tag itself is being made, and `tag.id` is one that only this screen knows. */
  | { type: "add"; key: number; tag: Tag; provisional: boolean }
  | { type: "remove"; key: number; id: TagId }
  /** The server has made the tag of a change, and given it an id. */
  | { type: "made"; key: number; tag: Tag }
  /** A change is over, confirmed or refused: the server's list says the rest. */
  | { type: "over"; key: number }
  /** What is on screen now, in its order. */
  | { type: "shown"; ids: readonly TagId[] };

/** `change` with the id that `from` stood in for replaced by the real one. */
function renamed(change: Change, key: number, from: TagId | undefined, tag: Tag): Change {
  if (change.kind === "add") {
    return change.key === key ? { ...change, tag, provisional: false } : change;
  }
  return change.id === from ? { ...change, id: tag.id } : change;
}

function made(pending: Pending, key: number, tag: Tag): Pending {
  const was = pending.changes.find((change) => change.key === key);
  const from = was?.kind === "add" ? was.tag.id : undefined;
  return {
    changes: pending.changes.map((change) => renamed(change, key, from, tag)),
    order: pending.order.map((id) => (id === from ? tag.id : id)),
  };
}

/**
 * The order to keep: what is on screen, where it is. A tag that is being taken off keeps its
 * place until that is over, so that it comes back there if the server refuses.
 */
function orderAfter({ changes, order }: Pending, shown: readonly TagId[]): TagId[] {
  const leaving = new Set(
    changes.flatMap((change) => (change.kind === "remove" ? [change.id] : [])),
  );
  const now = new Set(shown);
  const kept = order.filter((id) => now.has(id) || leaving.has(id));
  const known = new Set(kept);
  return [...kept, ...shown.filter((id) => !known.has(id))];
}

const sameIds = (one: readonly TagId[], other: readonly TagId[]): boolean =>
  one.length === other.length && one.every((id, at) => id === other[at]);

export function pendingStep(pending: Pending, step: PendingStep): Pending {
  switch (step.type) {
    case "add":
      return {
        ...pending,
        changes: [
          ...pending.changes,
          { key: step.key, kind: "add", tag: step.tag, provisional: step.provisional },
        ],
      };
    case "remove":
      return {
        ...pending,
        changes: [...pending.changes, { key: step.key, kind: "remove", id: step.id }],
      };
    case "made":
      return made(pending, step.key, step.tag);
    case "over":
      return { ...pending, changes: pending.changes.filter(({ key }) => key !== step.key) };
    case "shown": {
      const order = orderAfter(pending, step.ids);
      // The same object while nothing moved, so that telling it every time draws nothing anew.
      return sameIds(pending.order, order) ? pending : { ...pending, order };
    }
  }
}

export interface ShownTag {
  tag: Tag;
  /** It is being made: no page of its own to lead to yet. */
  provisional: boolean;
}

function applied(server: readonly Tag[], changes: readonly Change[]): ShownTag[] {
  let shown: ShownTag[] = server.map((tag) => ({ tag, provisional: false }));
  for (const change of changes) {
    if (change.kind === "remove") {
      shown = shown.filter(({ tag }) => tag.id !== change.id);
    } else if (!shown.some(({ tag }) => tag.id === change.tag.id)) {
      shown.push({ tag: change.tag, provisional: change.provisional });
    }
  }
  return shown;
}

/** The tags to draw: the server's, with what is pending, in the order they had on screen. */
export function shownTags(server: readonly Tag[], pending: Pending): ShownTag[] {
  const place = new Map(pending.order.map((id, at) => [id, at]));
  const end = pending.order.length;
  return applied(server, pending.changes)
    .map((shown, at) => ({ shown, at: place.get(shown.tag.id) ?? end + at }))
    .sort((one, other) => one.at - other.at)
    .map(({ shown }) => shown);
}

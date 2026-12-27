import * as Y from "yjs";

import { textItems } from "../collab/inlinePieces";
import { TRACKED } from "./trace";

/** Where a character lives in the shared document: its own Yjs id and its block's. */
interface Placement {
  item: string;
  container: string;
}

const key = (id: Y.ID | undefined, offset = 0): string =>
  id ? `${id.client}:${id.clock + offset}` : "root";

interface Placed extends Placement {
  char: string;
}

/** Every character that is there, as often as it is, with its place. */
function* charactersIn(parent: Y.XmlFragment): Generator<Placed> {
  const container = key(parent._item?.id);
  for (const child of parent.toArray()) {
    if (child instanceof Y.XmlElement) yield* charactersIn(child);
    if (!(child instanceof Y.XmlText)) continue;
    for (const { item, text } of textItems(child, () => false)) {
      if (item.deleted || text === null) continue;
      for (const { 0: char, index } of text.matchAll(TRACKED)) {
        yield { char, item: key(item.id, index), container };
      }
    }
  }
}

const placements = (page: Y.XmlFragment): Map<string, Placement> =>
  new Map(Array.from(charactersIn(page), ({ char, ...place }) => [char, place]));

/**
 * Explains failures by what each operation did to the shared document rather than by which change
 * made them visible, because changes arrive out of order.
 */
export class History {
  /** Operations that stored a character again under a new id. Two of them make a duplicate. */
  private readonly copiedBy = new Map<string, string[]>();
  /** Operations that deleted the block a character was in. */
  private readonly blockDeletedBy = new Map<string, Set<string>>();
  private readonly putBackBy = new Map<string, Set<string>>();
  private readonly known = new Set<string>();
  private readonly homes = new Map<string, string>();

  record(fragment: Y.XmlFragment, operation: string, act: () => void): void {
    const before = placements(fragment);
    act();
    const after = placements(fragment);
    const containers = new Set(Array.from(after.values(), ({ container }) => container));
    for (const [char, { item, container }] of before) {
      this.known.add(char);
      const now = after.get(char);
      if (now && now.item !== item) this.copied(char, operation);
      if (!containers.has(container)) {
        const deleters = this.blockDeletedBy.get(container) ?? new Set();
        this.blockDeletedBy.set(container, deleters.add(operation));
      }
    }
    for (const [char, { container }] of after) {
      if (!before.has(char) && this.known.has(char)) this.copied(char, operation);
      this.known.add(char);
      if (before.get(char)?.container !== container) this.homes.set(char, container);
    }
  }

  /**
   * Somebody's page gets a change, and may put its own text back. For a page link that writes the text
   * behind it again, which is somebody else's.
   */
  recordRepair(fragment: Y.XmlFragment, isOwn: (char: string) => boolean, act: () => void): void {
    const before = placements(fragment);
    act();
    const own = `${fragment.doc?.clientID ?? ""}:`;
    for (const [char, { item }] of placements(fragment)) {
      if (item.startsWith(own) && before.get(char)?.item !== item) {
        this.putBackBy.set(char, (this.putBackBy.get(char) ?? new Set()).add(own));
        if (!isOwn(char)) this.copied(char, "link");
      }
    }
  }

  /** Whether the two were put back by different pages, which can be at once and at the same place. */
  werePutBackApart(first: string, second: string): boolean {
    const others = this.putBackBy.get(second) ?? new Set<string>();
    return [...(this.putBackBy.get(first) ?? [])].some((page) =>
      [...others].some((other) => other !== page),
    );
  }

  private copied(char: string, operation: string): void {
    this.copiedBy.set(char, [...(this.copiedBy.get(char) ?? []), operation]);
  }

  wasCopiedBy(char: string, operation: string): boolean {
    return this.copiedBy.get(char)?.includes(operation) ?? false;
  }

  whyLost(char: string): string {
    const deleters = this.blockDeletedBy.get(this.homes.get(char) ?? "");
    return deleters ? [...deleters].toSorted().join("+") : "no block deletion";
  }

  whyDuplicated(char: string): string {
    return [...new Set(this.copiedBy.get(char) ?? ["unknown"])].toSorted().join("+");
  }
}

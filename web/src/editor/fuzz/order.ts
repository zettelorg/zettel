import { onlyPlace, type View } from "./view";

/**
 * Follows characters that were next to each other when somebody typed one of them. They may be torn
 * apart, but only a person can put them back together in another order, by moving and joining.
 */
export class Order {
  private readonly known = new Set<string>();
  private readonly pairs = new Map<string, readonly [string, string]>();

  /** Characters that are new in this view get their neighbours. */
  learn(view: View): void {
    const places = [...view.keys()].flatMap((char) => {
      const place = onlyPlace(view, char);
      return place && !place.isAlt ? [{ char, ...place }] : [];
    });
    const inOrder = places.toSorted((a, b) => a.at - b.at);
    for (const [index, { char, holder }] of inOrder.entries()) {
      const left = inOrder[index - 1];
      if (left?.holder !== holder) continue;
      if (this.known.has(char) && this.known.has(left.char)) continue;
      this.pairs.set(left.char + char, [left.char, char]);
    }
    for (const { char } of places) this.known.add(char);
  }

  private inverted(view: View): (readonly [string, string])[] {
    return [...this.pairs.values()].flatMap(([first, second]) => {
      const [a, b] = [onlyPlace(view, first), onlyPlace(view, second)];
      if (!a || !b) return [];
      return a.holder === b.holder && a.at > b.at ? [[first, second] as const] : [];
    });
  }

  /** Somebody has seen them apart, so what they do next may change the order. */
  forgive(view: View): void {
    for (const [key, [first, second]] of this.pairs) {
      const [a, b] = [onlyPlace(view, first), onlyPlace(view, second)];
      if (a && b && a.holder !== b.holder) this.pairs.delete(key);
    }
  }

  /** Text whose neighbour somebody deleted has nothing to say about where that belongs. */
  forget(isDeleted: (char: string) => boolean): void {
    for (const [key, pair] of this.pairs) if (pair.some(isDeleted)) this.pairs.delete(key);
  }

  /** Whatever a person's own operation did to the order was meant. */
  accept(view: View): void {
    for (const [first, second] of this.inverted(view)) this.pairs.delete(first + second);
  }

  /** Neighbours that are in the same block in the wrong order, and nobody did that. */
  scrambled(view: View): (readonly [string, string])[] {
    return this.inverted(view);
  }
}

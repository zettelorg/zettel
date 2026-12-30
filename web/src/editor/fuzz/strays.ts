import { onlyPlace, type Sighting, type View } from "./view";

/** The characters on both sides of one, when somebody typed it. `null` is the end of the line. */
interface Beside {
  before: string | null;
  after: string | null;
}

/** The characters of each line, in order, without the description of an image. */
function linesOf(view: View): Map<number, string[]> {
  const places = [...view].flatMap(([char, all]) =>
    all.flatMap(({ holder, at, isAlt }) => (isAlt ? [] : [{ char, holder, at }])),
  );
  const lines = new Map<number, string[]>();
  for (const { char, holder } of places.toSorted((a, b) => a.at - b.at))
    lines.set(holder, [...(lines.get(holder) ?? []), char]);
  return lines;
}

/** Where both of them are now. `null` where the line ends. */
type Sides = readonly [Sighting | null, Sighting | null];

/** `null` when one of them is gone, or is there twice, or when there was none. */
function sidesIn(view: View, { before, after }: Beside): Sides | null {
  const sides = [before, after].map((one) => (one === null ? null : onlyPlace(view, one)));
  const [left = null, right = null] = sides;
  const isGone = (before !== null && !left) || (after !== null && !right);
  return isGone || (!left && !right) ? null : [left, right];
}

const isBetween = (place: Sighting, [left, right]: Sides): boolean =>
  (!left || (left.holder === place.holder && left.at < place.at)) &&
  (!right || (right.holder === place.holder && place.at < right.at));

/** With fewer letters in a line, nobody can tell that they are the same ones where they are written again. */
const TELLING = 4;

/**
 * Follows where people have typed. What was on both sides of a text can be torn apart, moved or deleted by
 * others, and then nobody can say where the text belongs. But as long as both sides stand next to each other, it
 * has to stand between them.
 */
export class Strays {
  private readonly typed = new Map<string, Beside>();

  /** Somebody has typed `chars`, and sees this. */
  learn(view: View, chars: ReadonlySet<string>): void {
    for (const line of linesOf(view).values()) {
      for (const [index, char] of line.entries()) {
        if (!chars.has(char) || this.typed.has(char)) continue;
        const isOther = (one: string) => !chars.has(one);
        if (line.filter(isOther).length < TELLING) continue;
        this.typed.set(char, {
          before: line.slice(0, index).findLast(isOther) ?? null,
          after: line.slice(index + 1).find(isOther) ?? null,
        });
      }
    }
  }

  /** Whoever sees a character and takes it away from its place, or what is beside it, means that. */
  accept(before: View, after: View): void {
    const known = new Set(this.strayed(before));
    const wasMeant = (char: string) =>
      !known.has(char) || (this.isApart(before, char) && !this.isApart(after, char));
    // All are looked at before one is forgotten: what is known of one says something of its neighbours.
    const meant = this.strayed(after).filter(wasMeant);
    for (const char of meant) this.typed.delete(char);
  }

  /**
   * The characters that are not where they were typed, with what they were typed between. `strayed` are in the text of
   * something else, and `apart` in a line of their own: the server makes one for whoever is away.
   */
  find(view: View): { strayed: string[]; apart: string[] } {
    const found = { strayed: new Array<string>(), apart: new Array<string>() };
    for (const char of this.strayed(view)) {
      const { before, after } = this.typed.get(char) ?? { before: null, after: null };
      found[this.isApart(view, char) ? "apart" : "strayed"].push(
        `${before ?? ""}[${char}]${after ?? ""}`,
      );
    }
    return found;
  }

  /** Whether it is in a line in which there is only what people have typed. */
  private isApart(view: View, char: string): boolean {
    const line = linesOf(view).get(onlyPlace(view, char)?.holder ?? -1) ?? [];
    return line.every((one) => this.typed.has(one));
  }

  private strayed(view: View): string[] {
    const lines = linesOf(view);
    return [...this.typed].flatMap(([char, beside]) => {
      const place = onlyPlace(view, char);
      const sides = sidesIn(view, beside);
      const isKnown = place !== null && sides !== null && this.areTogether(lines, sides, beside);
      return isKnown && !isBetween(place, sides) ? [char] : [];
    });
  }

  /** Whether nothing stands between both sides, or behind the last or in front of the first, but what was typed. */
  private areTogether(
    lines: ReadonlyMap<number, string[]>,
    [left, right]: Sides,
    { before, after }: Beside,
  ): boolean {
    if (left && right && left.holder !== right.holder) return false;
    const line = lines.get((left ?? right)?.holder ?? -1) ?? [];
    const from = before === null ? 0 : line.indexOf(before) + 1;
    const to = after === null ? line.length : line.indexOf(after);
    return from <= to && line.slice(from, to).every((char) => this.typed.has(char));
  }
}

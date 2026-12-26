import { OBJECT } from "./inlinePieces";

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Letters of the usual scripts. Each is one character, whatever other one of these is next to it. */
export const isPlain = (text: string): boolean =>
  /^[\t\n -\u02ff\u0370-\u0482\u3041-\u3096\u4e00-\u9fff]*$/.test(text);

/**
 * Puts the units of a block together to what a person takes for one character: an emoji of several
 * emoji, a flag, a letter with its accents. The parts of these are shared by many, so they neither tell
 * a place nor are one. An inline node is one unit, whatever stands for it.
 */
export function charactersOf(units: readonly string[]): string[] {
  const characters: string[] = [];
  let text = "";
  const finish = () => {
    if (isPlain(text)) for (const letter of text) characters.push(letter);
    else for (const { segment } of segmenter.segment(text)) characters.push(segment);
    text = "";
  };
  for (const unit of units) {
    if (isNode(unit)) {
      finish();
      characters.push(unit);
    } else text += unit;
  }
  finish();
  return characters;
}

const isNode = (unit: string): boolean => unit.startsWith(OBJECT);

/** How many units the characters were. */
export const sizeOf = (characters: readonly string[]): number =>
  characters.reduce((size, one) => size + (isNode(one) ? 1 : one.length), 0);

/** Where the character begins and ends that a place is inside of, or twice the place itself. */
export function edgesAround(text: string, at: number): readonly [number, number] {
  const found = segmenter.segment(text).containing(at);
  if (!found || found.index === at) return [at, at];
  return [found.index, found.index + found.segment.length];
}

import type { Node } from "@tiptap/pm/model";

import { idOf, isTextBlock } from "../../flat/model";
import { displayKind } from "../../schema/kinds";
import { endOf, type Part, sentIndents } from "./marked";

/**
 * What becomes of the marked blocks, decided before anything is changed. **The page is then what stood before the
 * marked letters, the suggestion, and what stood behind them**: a block of the page either becomes one of the
 * suggestion, or keeps only what was not marked of it, or is gone, and each new block stands between two of these.
 */

/** A block of the page that stays, and what of the suggestion it has in the place of its marked text. */
export interface Staying {
  part: Part;
  node: Node | null;
  indent: number;
}

/** Between two blocks that stay: what goes there, and what comes there. */
export interface Gap {
  from: number;
  to: number;
  gone: Node[];
  /** `was`: the marked block that it is, which stood in another place. */
  nodes: { node: Node; indent: number; was: Node | null }[];
}

export interface Plan {
  staying: Staying[];
  /** One more than there are blocks that stay: `gaps[n]` is in front of `staying[n]`. */
  gaps: Gap[];
}

/** What marked blocks and the suggestion are to each other. */
export interface Matching {
  parts: readonly Part[];
  nodes: readonly Node[];
  /** Whether a block is one that was not sent, because nobody but the page knows what it is. */
  isUnknown: (node: Node) => boolean;
}

interface Pair {
  part: number;
  node: number | null;
}

const kindOf = (node: Node): string =>
  isTextBlock(node) ? displayKind(node.attrs["kind"]) : node.type.name;

const hasHead = ({ from }: Part): boolean => from > 0;
const hasTail = ({ node, to }: Part): boolean => to < node.content.size;

/** Whether words that were not marked go on in this block: it says that it is that one, or it is one like it. */
function goesOn({ parts, nodes }: Matching, part: Part, at: number): boolean {
  const node = nodes[at];
  if (node === undefined || !node.inlineContent || kindOf(node) !== kindOf(part.node)) return false;
  const id = idOf(node);
  return id === null || id === idOf(part.node) || !parts.some((other) => idOf(other.node) === id);
}

/** Blocks that are marked as a whole and that the suggestion says are still the same, one behind the other. */
function wholeOnes({ parts, nodes, isUnknown }: Matching, from: number, [next, end]: Between) {
  const pairs: Pair[] = [];
  let first = next;
  for (let part = from; part < parts.length; part++) {
    const node = parts[part]?.node;
    if (node === undefined || isUnknown(node)) {
      pairs.push({ part, node: null });
      continue;
    }
    const id = idOf(node);
    const found = nodes.findIndex((one, n) => n >= first && n < end && idOf(one) === id);
    if (id === null || found === -1) continue;
    pairs.push({ part, node: found });
    first = found + 1;
  }
  return pairs;
}

/** From one place in the suggestion to before another. */
type Between = readonly [number, number];

/** The blocks that stay, each with what it becomes, both in the order of the page. */
function pairsOf(matching: Matching): Pair[] {
  const { parts, nodes } = matching;
  const cutFirst = parts.slice(0, 1).filter(hasHead);
  const cutLast = parts.slice(1).slice(-1).filter(hasTail);
  const before = cutFirst.map((part): Pair => ({
    part: 0,
    node: goesOn(matching, part, 0) ? 0 : null,
  }));
  const next = before.some(({ node }) => node !== null) ? 1 : 0;
  const last = nodes.length - 1;
  const behind = cutLast.map((part): Pair => ({
    part: parts.length - 1,
    node: last >= next && goesOn(matching, part, last) ? last : null,
  }));
  const end = behind.some(({ node }) => node !== null) ? last : nodes.length;
  const whole = { ...matching, parts: parts.slice(0, parts.length - behind.length) };
  return [...before, ...wholeOnes(whole, before.length, [next, end]), ...behind];
}

/** The indent of each block of the suggestion on the page. A new one stands as deep as those that it came with. */
function indentsOf({ parts, nodes, isUnknown }: Matching, pairs: readonly Pair[]): number[] {
  // Counted as they were sent, and what was not sent has no indent there.
  const known = parts.filter(({ node }) => !isUnknown(node));
  const indents = sentIndents(known.map(({ indent }) => indent));
  const sent = parts.map((part) => indents[known.indexOf(part)]);
  let deeper = known[0]?.indent ?? 0;
  return nodes.map((node, n) => {
    const own = pairs.find((pair) => pair.node === n)?.part;
    if (own !== undefined) deeper = (parts[own]?.indent ?? 0) - (sent[own] ?? 0);
    return deeper + Number(node.attrs["indent"]);
  });
}

/** For each block of the suggestion that is new in its place, the marked block that it was in another one. */
function movedOnes({ parts, nodes, isUnknown }: Matching, pairs: readonly Pair[]): (Node | null)[] {
  const gone = new Map(
    parts
      .filter((part, n) => !pairs.some((pair) => pair.part === n) && !isUnknown(part.node))
      .map(({ node }) => [idOf(node), node]),
  );
  return nodes.map((node, n) => {
    const id = idOf(node);
    const was = gone.get(id) ?? null;
    if (id === null || was?.type !== node.type || pairs.some((pair) => pair.node === n))
      return null;
    // Whatever names it once more is a copy.
    gone.delete(id);
    return was;
  });
}

/** For each gap, from which block of the suggestion to before which it has. What is new stands as far up as it can. */
function newOnes(pairs: readonly Pair[], count: number, isBehindFirst: boolean): Between[] {
  let next = 0;
  return Array.from({ length: pairs.length + 1 }, (_, n): Between => {
    const above = pairs[n - 1]?.node ?? null;
    if (above !== null) next = above + 1;
    // What was not marked of the first block stands in front of everything new.
    if (n === 0 && isBehindFirst) return [0, 0];
    const from = next;
    next = pairs.slice(n).find(({ node }) => node !== null)?.node ?? count;
    return [from, next];
  });
}

/** Where the gap in front of a block that stays begins and ends, and what goes there. */
function placeOf(parts: readonly Part[], above: Pair | undefined, below: Pair | undefined) {
  const [upper, lower] = [above && parts[above.part], below && parts[below.part]];
  const last = parts.at(-1);
  return {
    from: upper ? endOf(upper) : (parts[0]?.pos ?? 0),
    to: lower ? lower.pos : last ? endOf(last) : 0,
    gone: parts.slice(above ? above.part + 1 : 0, below?.part).map(({ node }) => node),
  };
}

export function planOf(matching: Matching): Plan {
  const { parts, nodes } = matching;
  const pairs = pairsOf(matching);
  const indents = indentsOf(matching, pairs);
  const indentAt = (n: number): number => indents[n] ?? 0;
  const moved = movedOnes(matching, pairs);
  const between = newOnes(pairs, nodes.length, parts.slice(0, 1).some(hasHead));
  const gaps = between.map(([from, to], n): Gap => ({
    ...placeOf(parts, pairs[n - 1], pairs[n]),
    nodes: nodes.slice(from, to).map((node, at) => ({
      node,
      indent: indentAt(from + at),
      was: moved[from + at] ?? null,
    })),
  }));
  const staying = pairs.flatMap(({ part, node }): Staying[] => {
    const own = parts[part];
    if (own === undefined) return [];
    if (node === null) return [{ part: own, node: null, indent: own.indent }];
    return [{ part: own, node: nodes[node] ?? null, indent: indentAt(node) }];
  });
  return { staying, gaps };
}

import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

import type { Run } from "./runs";
import { MOST_PLACES, sharedParts } from "./sharedParts";
import type { Span } from "./spans";

/** A run of one piece, or of many as somebody who typed it now and then has left it. */
function run(client: number, text: string, piece = text.length): Run {
  const spans: Span[] = [];
  for (let at = 0; at < text.length; at += piece) {
    spans.push({ client, clock: at, len: Math.min(piece, text.length - at) });
  }
  return { text, spans, holder: new Y.XmlElement("textBlock") };
}

function share(old: string, now: string, piece?: number) {
  const all = (spans: readonly Span[]) => spans;
  const isBefore = vi.fn(() => true);
  const parts = sharedParts([run(1, old, piece)], [run(2, now, piece)], {
    free: all,
    unknown: all,
    isBefore,
  });
  const textOf = (text: string, spans: readonly Span[]) =>
    spans.map(({ clock, len }) => text.slice(clock, clock + len)).join("");
  return {
    steps: isBefore.mock.calls.length,
    texts: parts.map(({ from, to }) => [textOf(old, from), textOf(now, to)]),
  };
}

describe("the parts that two texts share", () => {
  it("are as long as they can be, whatever stands beside them and however they are divided", () => {
    const [old, now] = ["The fox jumps over the lazy dog", "now  over the lazy dogs"];
    for (const piece of [1, 3, 100]) {
      expect(share(old, now, piece).texts).toEqual([[" over the lazy dog", " over the lazy dog"]]);
    }
  });

  it("are none where nobody can tell which of two it is, or where they are short", () => {
    expect(share("Is it so? Is it so?", "He:Is it so?").texts).toEqual([]);
    expect(share("the fox", "the fox!").texts).toEqual([]);
  });

  it("are each found once", () => {
    expect(share("lazy dogs", "lazy dogs and lazy dogs").texts).toEqual([
      ["lazy dogs", "lazy dogs"],
    ]);
  });

  const indented = (count: number) =>
    Array.from({ length: count }, (_, line) => `            call(${line});\n`).join("");

  it.each([
    ["1,000 indented lines", indented(1000)],
    ["a row of 20,000 dashes", "-".repeat(20_000)],
    ["one letter 100,000 times", "a".repeat(100_000)],
    ["a word 10,000 times", "word ".repeat(10_000)],
  ])("are looked for in steps by the length of the text: %s", (_what, text) => {
    // Beside something else, so that they are not the same as a whole, and in many pieces.
    for (const piece of [10, text.length]) {
      expect(share(`${text}x`, `y${text}`, piece).steps).toBeLessThanOrEqual(
        MOST_PLACES * text.length,
      );
    }
  });

  it("are found beside what repeats: the lines themselves say where they are from", () => {
    const code = indented(1000);
    const found = share(`${code}x`, `y${code}`)
      .texts.map(([from]) => from)
      .join("");
    expect(found.length).toBeGreaterThan(code.length - 100);
  });
});

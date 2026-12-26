import { expect, it } from "vitest";

import { SpanSet } from "./spans";

const span = (clock: number, len: number, client = 1) => ({ client, clock, len });
const short = (spans: Iterable<{ clock: number; len: number }>) =>
  Array.from(spans, ({ clock, len }) => `${clock}+${len}`).join(" ");

it("tells what of a span is in the set and what is not", () => {
  const set = new SpanSet([span(20, 5), span(5, 5), span(7, 6), span(0, 100, 2)]);
  expect(short(set.within(span(0, 30)))).toBe("5+8 20+5");
  expect(short(set.without(span(0, 30)))).toBe("0+5 13+7 25+5");
  expect(short(set.within(span(8, 2)))).toBe("8+2");
  expect(short(set.without(span(8, 2)))).toBe("");
  expect(short(set.without(span(3, 4, 3)))).toBe("3+4");
});

it("joins what touches, wherever it is added", () => {
  const set = new SpanSet([]);
  for (const one of [span(10, 2), span(0, 2), span(4, 2), span(2, 2), span(1, 10)]) set.add(one);
  expect(short(set.within(span(0, 50)))).toBe("0+12");
  expect([...set.toDeleteSet().clients]).toEqual([[1, [{ clock: 0, len: 12 }]]]);
});

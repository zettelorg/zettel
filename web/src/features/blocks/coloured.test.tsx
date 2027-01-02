import { act, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { drawn } from "@/test/drawn";
import { latest } from "@/test/held-reader";
import { holdNear } from "@/test/near";
import { WHY_PLAIN } from "@/ui/shown/code/plain";
import type { Wanted } from "@/ui/shown/code/protocol";
import { tokenize } from "@/ui/shown/code/tokenizer";
import type { ToWorker } from "@/ui/shown/worker/port";

import { Coloured } from "./coloured";
import { noSources } from "./sources";

// The worker reads code when the test says so.
vi.mock("@/ui/shown/code/spawn", () => import("@/test/held-reader"));

const FIRST = "fn first() {}";
const SECOND = "let second = 2;";

const work = (code: string): ToWorker<Wanted> => ({
  is: "work",
  wanted: { grammar: "rust", code },
});

const code = (text: string) => (
  <Coloured
    content={{ type: "code", language: "rust", long_lines: "scroll", text }}
    sources={noSources}
  />
);

/** The worker answers the code that it has. */
const read = (text: string) =>
  act(async () => {
    latest().say({ is: "done", done: tokenize("rust", text) });
    await Promise.resolve();
  });

const pieces = (container: HTMLElement) =>
  [...container.querySelectorAll("pre code span")].map((piece) => piece.textContent);

/** What the worker was given since the test began. */
let before = 0;
const given = () => latest().given.slice(before);

beforeEach(() => {
  before = 0;
});

describe("code that is only read", () => {
  it("never has the colours of other code: when its text changes it is plain until its own pieces come", async () => {
    const { container, rerender } = render(code(FIRST));
    expect(given()).toEqual([work(FIRST)]);
    await read(FIRST);
    expect(pieces(container)).toContain("fn");

    rerender(code(SECOND));
    expect(container.querySelector("pre code")?.textContent).toBe(SECOND);
    expect(pieces(container)).toEqual([]);
    expect(given()).toEqual([work(FIRST), work(SECOND)]);
    await read(SECOND);
    expect(pieces(container)).toContain("let");
    expect(container.querySelector("pre code")?.textContent).toBe(SECOND);
  });

  it("is not given to the worker once it has left the page while it waited its turn", async () => {
    before = latest().given.length;
    const { unmount } = render(
      <>
        {code("fn a() {}")}
        {code("fn b() {}")}
      </>,
    );
    expect(given()).toEqual([work("fn a() {}")]);
    unmount();
    // The answer for what is gone is nobody's, and the one that waited is never asked for.
    await read("fn a() {}");
    expect(given()).toEqual([work("fn a() {}")]);
  });
});

it("says in one line above it why it has no colours", async () => {
  const line = (container: HTMLElement) => container.querySelector(".rb-code-language");
  const short = render(code(FIRST));
  expect(line(short.container)).toHaveTextContent(/^rust$/);
  await act(async () => {
    latest().say({ is: "done", done: "many" });
    await Promise.resolve();
  });
  expect(line(short.container)).toHaveTextContent(`rust · ${WHY_PLAIN.many}`);
  const long = render(code("let a = 1;\n".repeat(2000)));
  expect(line(long.container)).toHaveTextContent(`rust · ${WHY_PLAIN.long}`);
  // Nobody misses colours in a language that has none.
  const other = render(
    <Coloured
      content={{
        type: "code",
        language: "klingon",
        long_lines: "scroll",
        text: "x".repeat(30_000),
      }}
      sources={noSources}
    />,
  );
  expect(line(other.container)).toHaveTextContent(/^klingon$/);
});

it("is read only near the screen, and is asked for no more when it is far again before its turn", async () => {
  const near = holdNear();
  const { container } = render(
    <>
      {code(FIRST)}
      {code(SECOND)}
    </>,
  );
  const [one, other] = container.children;
  if (!one || !other) throw new Error("There is no code");
  await drawn();
  const sofar = latest().given.length;
  const since = () => latest().given.slice(sofar);
  act(() => near.say(one, true));
  act(() => near.say(other, true));
  act(() => near.say(other, false));
  await read(FIRST);
  expect(since()).toEqual([work(FIRST)]);
  expect(pieces(container)).toContain("fn");
  act(() => near.say(other, true));
  await read(SECOND);
  expect(pieces(container)).toContain("let");
  // What has been read is not asked for again.
  act(() => near.say(one, false));
  act(() => near.say(one, true));
  expect(since()).toEqual([work(FIRST), work(SECOND)]);
});

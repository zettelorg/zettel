import { act, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { latest } from "@/test/held-reader";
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

import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { pictures } from "@/test/diagrams";
import { frames } from "@/test/frames";
import { draw } from "@/ui/shown/diagram/draw";

import { Blocks } from "./blocks";
import { DRAWN_AT_ONCE } from "./drawn";
import { noSources, type ReadBlock } from "./sources";

// Counted here, and not drawn: what a drawing costs is not what this test is about.
vi.mock(import("@/ui/shown/diagram/draw"), async (original) => ({
  ...(await original()),
  draw: vi.fn(() => ({
    drawn: Promise.resolve({
      is: "drawn" as const,
      drawing: {
        svg: '<svg xmlns="http://www.w3.org/2000/svg"/>',
        width: 10,
        height: 10,
        name: "Diagram",
      },
    }),
    drop: () => undefined,
  })),
}));

/** A long text of which every other block is a diagram, and the others are HTML. */
const long = (count: number): ReadBlock[] =>
  Array.from({ length: count }, (_, at) => ({
    id: null,
    indent: 0,
    content:
      at % 2 === 0
        ? {
            type: "code",
            language: "mermaid",
            long_lines: "scroll",
            text: `flowchart LR\nA --> B${at}`,
          }
        : { type: "html", height: null, text: `<p>${at}</p>` },
  }));

describe("the diagrams and the HTML of a long text", () => {
  // What bounds the work of a page with thousands of them is `useDrawn`: a block that is not drawn
  // yet draws no picture and makes no frame.
  it("are drawn and framed only as far as the text is drawn, a part more when the reader asks", async () => {
    const half = DRAWN_AT_ONCE / 2;
    render(<Blocks blocks={long(3 * DRAWN_AT_ONCE)} sources={noSources} />);
    await waitFor(() => expect(pictures()).toHaveLength(half));
    expect(frames()).toHaveLength(half);
    expect(draw).toHaveBeenCalledTimes(half);

    await userEvent.click(screen.getByRole("button", { name: "Show 200 more blocks" }));
    await waitFor(() => expect(pictures()).toHaveLength(2 * half));
    expect(frames()).toHaveLength(2 * half);
    expect(draw).toHaveBeenCalledTimes(2 * half);
  });
});

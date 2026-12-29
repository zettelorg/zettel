import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Block, BlockChange } from "@/api/types";
import { drawnIn, FLOW, pictures } from "@/test/diagrams";
import { ready } from "@/test/frames";

import { history, openHistory, today, V } from "./history-testing";
import { serve } from "./testing";

const diagram = (text: string): Block => ({
  id: null,
  indent: 0,
  content: { type: "code", language: "mermaid", text },
});

const html = (text: string, height: number | null = null): Block => ({
  id: null,
  indent: 0,
  content: { type: "html", height, text },
});

const END = "flowchart LR\nA[Start] --> C[End]";
const WRONG = `${FLOW} -->`;

const changes: BlockChange[] = [
  { change: "same", block: diagram(FLOW) },
  { change: "changed", before: diagram(FLOW), after: diagram(END) },
  { change: "added", block: html("<b>new</b>", 300) },
  { change: "removed", block: diagram(WRONG) },
];

const framesIn = (place: HTMLElement) => [...place.querySelectorAll<HTMLIFrameElement>("iframe")];

describe("an older version of a page with blocks that show something", () => {
  it("draws its diagrams, the one before a change too, and frames its HTML, as the page itself does", async () => {
    const served = serve({
      more: history([today(1)], {
        [`GET ${V}/{version_id}/changes`]: () => ({ blocks: changes }),
      }),
    });
    const { dialog } = await openHistory(served);
    await waitFor(() => expect(pictures(dialog)).toHaveLength(3));
    // The line that changed has both of its pictures: the one after, and the one before.
    const drawn = pictures(dialog).map(drawnIn);
    expect(drawn.map((picture) => picture.includes(">End<"))).toEqual([false, true, false]);
    expect(drawn.every((picture) => picture.includes(">Start<"))).toBe(true);

    // The HTML is in the frame of the empty page, as high as it was made, and nowhere else.
    await waitFor(() => expect(framesIn(dialog)).toHaveLength(1));
    const [frame] = framesIn(dialog);
    if (!frame) throw new Error("There is no frame");
    expect(frame).toHaveAttribute("src", "/sandbox/still");
    expect(frame).toHaveAttribute("sandbox", "allow-scripts");
    expect(frame.parentElement).toHaveStyle({ blockSize: "300px" });
    expect(ready(frame)).toEqual([[{ html: "<b>new</b>" }, "*"]]);
    expect(dialog).not.toHaveTextContent("new");

    // One that cannot be drawn is its source, with one line. Nothing here can be edited.
    const said = within(dialog).getByText(
      "This diagram has a mistake in it, so it cannot be drawn.",
    );
    expect(said).toHaveAttribute("role", "status");
    const sources = [...dialog.querySelectorAll("pre code")].map((code) => code.textContent);
    expect(sources).toEqual([WRONG]);
    expect(screen.queryByRole("button", { name: /actions$/ })).not.toBeInTheDocument();
    expect(dialog.querySelector("script, object, embed, foreignObject")).toBeNull();
  });
});

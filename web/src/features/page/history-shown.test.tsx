import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Block, BlockChange } from "@/api/types";
import { drawnIn, FLOW, pictures } from "@/test/diagrams";
import { ready } from "@/test/frames";

import { history, openHistory, today, V } from "./history-testing";
import { serve } from "./testing";

const diagram = (text: string): Block => ({
  id: null,
  indent: 0,
  content: { type: "code", language: "mermaid", long_lines: "scroll", text },
});

const html = (text: string, height: number | null = null): Block => ({
  id: null,
  indent: 0,
  content: { type: "html", height, text },
});

const END = "flowchart LR\nA[Start] --> C[End]";
const WRONG = `${FLOW} -->`;

const OLD = "<i>old</i>";
const NEW = "<i>new</i>";

const changes: BlockChange[] = [
  { change: "same", block: diagram(FLOW) },
  { change: "changed", before: diagram(FLOW), after: diagram(END) },
  { change: "added", block: html("<b>new</b>", 300) },
  { change: "changed", before: html(OLD), after: html(NEW) },
  { change: "removed", block: diagram(WRONG) },
];

const framesIn = (place: HTMLElement) => [...place.querySelectorAll<HTMLIFrameElement>("iframe")];

const sourcesIn = (place: HTMLElement) =>
  [...place.querySelectorAll("pre code")].map((code) => code.textContent);

const CHANGED = {
  diagram: "This diagram changed, so its source is shown.",
  html: "This HTML block changed, so its source is shown.",
};

async function compared() {
  const served = serve({
    more: history([today(1)], {
      [`GET ${V}/{version_id}/changes`]: () => ({ blocks: changes }),
    }),
  });
  const { dialog } = await openHistory(served);
  await waitFor(() => expect(pictures(dialog)).toHaveLength(1));
  await waitFor(() => expect(framesIn(dialog)).toHaveLength(1));
  return dialog;
}

describe("an older version of a page with blocks that show something", () => {
  it("draws a diagram and frames HTML that did not change, or that is all new or all gone, as the page itself does", async () => {
    const dialog = await compared();
    const [picture] = pictures(dialog);
    if (!picture) throw new Error("There is no picture");
    expect(drawnIn(picture)).toContain(">Done<");

    // The HTML is in the frame of the empty page, as high as it was made, and nowhere else.
    const [frame] = framesIn(dialog);
    if (!frame) throw new Error("There is no frame");
    expect(frame).toHaveAttribute("src", "/sandbox/still");
    expect(frame).toHaveAttribute("sandbox", "allow-scripts");
    expect(frame.parentElement).toHaveStyle({ blockSize: "300px" });
    expect(ready(frame)).toEqual([[{ html: "<b>new</b>" }, "*"]]);
    expect(dialog).not.toHaveTextContent("new</b>");

    // One that cannot be drawn is its source, with one line. Nothing here can be edited.
    const said = within(dialog).getByText(
      "This diagram has a mistake in it, so it cannot be drawn.",
    );
    expect(said).toHaveAttribute("role", "status");
    expect(sourcesIn(dialog)).toContain(WRONG);
    expect(screen.queryByRole("button", { name: /actions$/ })).not.toBeInTheDocument();
    expect(dialog.querySelector("script, object, embed, foreignObject")).toBeNull();
  });

  it("has what changed in such a block as its source, before and after, and shows it only to a reader who asks, block by block", async () => {
    const dialog = await compared();
    const inDialog = within(dialog);
    // Both sides of each change, as they were typed: two pictures would not say what is different.
    expect(sourcesIn(dialog)).toEqual([END, FLOW, NEW, OLD, WRONG]);
    for (const words of [CHANGED.diagram, CHANGED.html]) {
      const said = inDialog.getAllByText(words);
      expect(said).toHaveLength(2);
      // That is how the text is, and no news for a screen reader.
      for (const one of said) expect(one).not.toHaveAttribute("role");
    }

    // The diagram after the change, drawn because the reader asked. The one before it stays its source.
    const [after] = inDialog.getAllByRole("button", { name: "Show the diagram" });
    if (!after) throw new Error("There is no button");
    await userEvent.click(after);
    await waitFor(() => expect(pictures(dialog)).toHaveLength(2));
    expect(
      pictures(dialog)
        .map(drawnIn)
        .filter((drawn) => drawn.includes(">End<")),
    ).toHaveLength(1);
    expect(sourcesIn(dialog)).toEqual([FLOW, NEW, OLD, WRONG]);
    expect(inDialog.getAllByText(CHANGED.diagram)).toHaveLength(1);
    expect(inDialog.getAllByRole("button", { name: "Show the diagram" })).toHaveLength(1);
    // The same button leads back, and the keyboard is still on it.
    const back = inDialog.getByRole("button", { name: "Show the source" });
    expect(back).toHaveFocus();
    await userEvent.click(back);
    expect(sourcesIn(dialog)).toEqual([END, FLOW, NEW, OLD, WRONG]);
    expect(pictures(dialog)).toHaveLength(1);

    // The same for HTML: the one that is asked for is in a frame, the other is its source.
    const [, before] = inDialog.getAllByRole("button", { name: "Show what the HTML shows" });
    if (!before) throw new Error("There is no button");
    await userEvent.click(before);
    await waitFor(() => expect(framesIn(dialog)).toHaveLength(2));
    const [, old] = framesIn(dialog);
    if (!old) throw new Error("There is no frame");
    expect(ready(old)).toEqual([[{ html: OLD }, "*"]]);
    expect(sourcesIn(dialog)).toEqual([END, FLOW, NEW, WRONG]);
  });
});

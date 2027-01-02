import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { BlockContent, Inline, Mark } from "@/api/types";

import { Blocks } from "./blocks";
import { noSources, type ReadBlock } from "./sources";

const of = (content: BlockContent): ReadBlock => ({ indent: 0, content });
const marked = (text: string, ...marks: Mark[]): Inline => ({ type: "text", text, marks });
const show = (blocks: ReadBlock[]) => render(<Blocks blocks={blocks} sources={noSources} />);

describe("the blocks with more in them, to read", () => {
  it("lists the headings where the page does, leads to one, and opens what hides it", async () => {
    const heading = (level: "one" | "two", text: string) =>
      of({ type: "heading", level, text: [marked(text)] });
    const { container } = show([
      of({ type: "contents" }),
      heading("one", "Plan"),
      of({ type: "paragraph", text: [marked("Words")] }),
      heading("two", "Costs"),
      heading("one", "Later"),
    ]);
    const list = screen.getByRole("navigation", { name: "Headings of this page" });
    expect(
      within(list)
        .getAllByRole("button")
        .map(({ textContent }) => textContent),
    ).toEqual(["Plan", "Costs", "Later"]);
    // "Plan" hides its words and the smaller heading, and not the next large one.
    const [plan] = screen.getAllByRole("button", { name: "Show what is below" });
    if (!plan) throw new Error("Nothing folds");
    await userEvent.click(plan);
    expect(screen.getByText("Words")).not.toBeVisible();
    expect(screen.getByRole("heading", { name: "Later" })).toBeVisible();
    const led = vi.spyOn(Element.prototype, "scrollIntoView");
    await userEvent.click(within(list).getByRole("button", { name: "Costs" }));
    expect(screen.getByRole("heading", { name: "Costs" })).toBeVisible();
    expect(led.mock.contexts.at(-1)).toBe(container.querySelectorAll(".rb-blk")[3]);
  });

  it("draws a formula in a line and on its own, and says what is wrong with one", async () => {
    const { container } = show([
      of({ type: "paragraph", text: [marked("x^2", { type: "math" }, { type: "bold" })] }),
      of({ type: "code", language: "math", long_lines: "scroll", text: "\\frac{a}{b}" }),
      of({ type: "code", language: "math", long_lines: "scroll", text: "\\frac{a" }),
    ]);
    await waitFor(() => expect(container.querySelectorAll("math")).toHaveLength(2));
    expect(container.querySelector("strong msup")).not.toBeNull();
    expect(container.querySelector("mfrac")).not.toBeNull();
    // Each is read by itself, and this one can be the last.
    expect(await screen.findByText(/end of input/)).toBeVisible();
  });
});

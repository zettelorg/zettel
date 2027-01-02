import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { BlockContent } from "@/api/types";
import { testId } from "@/test/ids";

import { Blocks } from "./blocks";
import { noSources, type BlockSources, type ReadBlock } from "./sources";

const photo = testId("FileId", 1);
const sources: BlockSources = { ...noSources, file: (id) => `/files/${id}` };
const of = (content: BlockContent): ReadBlock => ({ indent: 0, content });
const show = (blocks: ReadBlock[]) => render(<Blocks blocks={blocks} sources={sources} />);

describe("how code and pictures look to a reader", () => {
  it("scrolls long lines of code or breaks them, as whoever wrote the page chose", () => {
    const { container } = show([
      of({ type: "code", language: null, long_lines: "scroll", text: "long" }),
      of({ type: "code", language: null, long_lines: "wrap", text: "broken" }),
    ]);
    const [long, broken] = container.querySelectorAll("pre");
    expect(long).toHaveAttribute("data-scrolls");
    expect(broken).not.toHaveAttribute("data-scrolls");
    // What scrolls has a stop for the Tab key, and nothing else has.
    expect(screen.getAllByRole("button")).toEqual([
      within(long ?? container).getByRole("button", { name: "Code. The arrow keys scroll it." }),
    ]);
  });

  it("has the signs of code joined by the font, until a run of them is very long", () => {
    const { container } = show(
      [399, 400].map((run) =>
        of({ type: "code", language: null, long_lines: "wrap", text: `a ${"=".repeat(run)}` }),
      ),
    );
    const [short, long] = container.querySelectorAll(".rb-code");
    expect(short).not.toHaveAttribute("data-long-signs");
    expect(long).toHaveAttribute("data-long-signs");
  });

  it("leaves up and down to the page while the keyboard is on code, which scrolls only sideways", () => {
    const { container } = show([
      of({ type: "code", language: null, long_lines: "scroll", text: "long" }),
    ]);
    const stop = screen.getByRole("button", { name: "Code. The arrow keys scroll it." });
    const scrollBy = vi.fn();
    const area = container.querySelector("pre");
    if (!area) throw new Error("There is no code");
    Object.assign(area, { scrollBy });
    for (const key of ["ArrowDown", "ArrowUp", "PageDown", "PageUp"]) {
      expect(fireEvent.keyDown(stop, { key })).toBe(true);
    }
    expect(scrollBy).not.toHaveBeenCalled();
    expect(fireEvent.keyDown(stop, { key: "ArrowRight" })).toBe(false);
    expect(scrollBy).toHaveBeenCalledWith({ left: 48, top: 0 });
    // Something that is higher than its place takes them.
    Object.defineProperty(area, "scrollHeight", { value: 100 });
    expect(fireEvent.keyDown(stop, { key: "ArrowDown" })).toBe(false);
    expect(scrollBy).toHaveBeenLastCalledWith({ left: 0, top: 48 });
  });

  it("puts a picture where its block says", () => {
    show([of({ type: "image", file_id: photo, alt: "The garden", width: 50, align: "end" })]);
    const picture = screen.getByRole("img", { name: "The garden" });
    expect(picture.closest("figure")).toHaveAttribute("data-align", "end");
  });

  it("plays a film and a sound that it knows as one, and links every other file", async () => {
    const [film, plan] = [testId("FileId", 2), testId("FileId", 3)];
    const known: BlockSources = { ...sources, kind: (id) => (id === film ? "video" : null) };
    const { container } = render(
      <Blocks
        sources={known}
        blocks={[
          of({ type: "file", file_id: film, name: "Trip.webm" }),
          of({ type: "file", file_id: plan, name: "Plan.pdf" }),
        ]}
      />,
    );
    await screen.findByLabelText("Trip.webm");
    const played = [...container.querySelectorAll("video, audio")];
    expect(played.map((one) => one.getAttribute("src"))).toEqual([`/files/${film}`]);
    expect(screen.getByRole("link", { name: "Trip.webm" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Plan.pdf" })).toBeInTheDocument();
  });
});

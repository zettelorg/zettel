import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { FLOW, pictures } from "@/test/diagrams";
import { frames } from "@/test/frames";

import { open, S, secret, shared } from "./testing";

/** Whether the file does not come when it is asked for. */
const lost = vi.hoisted(() => ({ parts: false }));

vi.mock("@/features/blocks/shownParts", (original) => {
  if (!lost.parts) return original();
  throw new Error("The file did not come");
});

const HTML = "<b>bold</b>";

const diagram: PublicBlock = {
  indent: 0,
  content: { type: "code", language: "mermaid", long_lines: "scroll", text: FLOW },
};
const html: PublicBlock = { indent: 0, content: { type: "html", height: null, text: HTML } };

function visit(block: PublicBlock) {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: [block] }) });
  return open(`/shared/${secret}`);
}

const sourcesIn = (container: HTMLElement) =>
  [...container.querySelectorAll("pre code")].map((code) => code.textContent);

// In this order: once the file has come, it is there for every block of every test after it.
describe("what shows a block and could not be fetched", () => {
  it("leaves a diagram as its source, with one line that says so and a way to try again", async () => {
    lost.parts = true;
    const { container } = visit(diagram);
    const said = await screen.findByText("This diagram could not be drawn.");
    expect(said).toHaveAttribute("role", "status");
    expect(sourcesIn(container)).toEqual([FLOW]);
    expect(pictures()).toEqual([]);
    expect(screen.queryByRole("status", { name: /^Loading/ })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Try again" })).toBeVisible();
  });

  it("leaves HTML as its source in the same way, and shows it when it is asked for again", async () => {
    lost.parts = true;
    const { container } = visit(html);
    const said = await screen.findByText("This HTML could not be shown.");
    expect(said).toHaveAttribute("role", "status");
    expect(sourcesIn(container)).toEqual([HTML]);
    expect(frames()).toEqual([]);
    expect(screen.queryByRole("status", { name: /^Loading/ })).not.toBeInTheDocument();

    lost.parts = false;
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(frames()).toHaveLength(1));
    expect(sourcesIn(container)).toEqual([]);
    expect(screen.queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();
  });
});

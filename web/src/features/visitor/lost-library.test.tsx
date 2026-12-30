import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { mockApi } from "@/test/api-mock";
import { FLOW, picture, pictures } from "@/test/diagrams";

import { open, S, secret, shared } from "./testing";

/** How many times more the library does not come when it is asked for. */
const lost = vi.hoisted(() => ({ library: 0 }));

vi.mock("mermaid", (original) => {
  if (lost.library === 0) return original();
  lost.library -= 1;
  throw new Error("The file did not come");
});

describe("the library that draws a diagram and could not be fetched", () => {
  // The only test of this file: nothing has been fetched before it.
  it("leaves the source as code with one line, and draws when it is asked for again", async () => {
    lost.library = 1;
    mockApi({
      [`GET ${S}`]: () =>
        shared({
          shows: "page",
          blocks: [
            {
              indent: 0,
              content: { type: "code", language: "mermaid", long_lines: "scroll", text: FLOW },
            },
          ],
        }),
    });
    const { container } = open(`/shared/${secret}`);
    const sources = () =>
      [...container.querySelectorAll("pre code")].map((code) => code.textContent);
    const said = await screen.findByText("This diagram could not be drawn.");
    expect(said).toHaveAttribute("role", "status");
    expect(sources()).toEqual([FLOW]);
    expect(pictures()).toEqual([]);
    expect(screen.queryByRole("status", { name: /^Loading/ })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await picture()).toContain(">Start<");
    expect(sources()).toEqual([]);
  });
});

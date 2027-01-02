import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { pictures } from "@/test/diagrams";
import { TOO_SLOW } from "@/ui/shown/diagram/mistake";

import { open, S, secret, shared } from "./testing";

// What ends a diagram is the door to the worker, with its own tests (`drawer.test.ts`). Here it has
// ended this one, until somebody has it tried again.
const ended = vi.hoisted(() => ({ isEnded: true }));
vi.mock(import("@/ui/shown/diagram/draw"), async (original) => {
  const slow = { is: "mistaken", mistake: { is: "slow" } } as const;
  const drawing = { svg: "<svg></svg>", width: 1, height: 1, name: "Two sets" };
  return {
    ...(await original()),
    draw: () => ({
      drawn: Promise.resolve(ended.isEnded ? slow : { is: "drawn", drawing }),
      drop: () => undefined,
    }),
    tryAgain: () => {
      ended.isEnded = false;
    },
  };
});

const SOURCE = "venn-beta\nset A\nset B";

const diagram: PublicBlock = {
  indent: 0,
  content: { type: "code", language: "mermaid", long_lines: "scroll", text: SOURCE },
};

it("a diagram that takes too long to draw is its source for a reader, with one line that says so and a way to try it again", async () => {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: [diagram] }) });
  const { container } = open(`/shared/${secret}`);
  const said = await screen.findByText(TOO_SLOW);
  expect(said).toHaveAttribute("role", "status");
  expect(container.querySelector("pre code")?.textContent).toBe(SOURCE);
  expect(pictures()).toEqual([]);
  expect(screen.queryByRole("status", { name: /^Loading/ })).not.toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(pictures()).toHaveLength(1));
  expect(screen.queryByText(TOO_SLOW)).not.toBeInTheDocument();
});

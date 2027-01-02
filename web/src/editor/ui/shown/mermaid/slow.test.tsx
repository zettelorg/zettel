import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { TOO_SLOW } from "@/ui/shown/diagram/mistake";

import { closePagesAfterEach } from "../../testing";
import { mermaid, openShown } from "../testing";

closePagesAfterEach();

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

it("a diagram that takes too long to draw says so in the editor, where its source can be changed, and is tried again when asked", async () => {
  openShown(mermaid("venn-beta\nset A\nset B"));
  const said = await screen.findByText(TOO_SLOW);
  expect(said).toHaveAttribute("role", "status");
  expect(screen.queryByRole("button", { name: /Show it large/ })).not.toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("button", { name: /Two sets/ })).toBeInTheDocument();
  expect(screen.queryByText(TOO_SLOW)).not.toBeInTheDocument();
});

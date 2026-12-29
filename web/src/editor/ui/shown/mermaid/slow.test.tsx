import { screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { TOO_SLOW } from "@/ui/shown/diagram/mistake";

import { closePagesAfterEach } from "../../testing";
import { mermaid, openShown } from "../testing";

closePagesAfterEach();

// What ends a diagram is the door to the worker, with its own tests (`drawer.test.ts`). Here it has
// ended this one.
vi.mock(import("@/ui/shown/diagram/draw"), async (original) => ({
  ...(await original()),
  draw: () => ({
    drawn: Promise.resolve({ is: "mistaken" as const, mistake: { is: "slow" as const } }),
    drop: () => undefined,
  }),
}));

it("a diagram that takes too long to draw says so in the editor, where its source can be changed, and offers nothing to press", async () => {
  openShown(mermaid("venn-beta\nset A\nset B"));
  const said = await screen.findByText(TOO_SLOW);
  expect(said).toHaveAttribute("role", "status");
  expect(screen.queryByRole("button", { name: /Show it large/ })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();
});

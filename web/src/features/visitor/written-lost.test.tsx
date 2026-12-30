import { waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { FLOW, pictures } from "@/test/diagrams";

import { open, S, secret, shared } from "./testing";

/** How often the file that shows code and HTML as the editor does was asked for. It never comes. */
const asked = vi.hoisted(() => ({ times: 0 }));

vi.mock("@/features/blocks/written", () => {
  asked.times += 1;
  throw new Error("The file did not come");
});

// One block, which asks once: a file that is asked for again is none that this mock keeps away.
const diagram: PublicBlock = {
  indent: 0,
  content: { type: "code", language: "mermaid", long_lines: "scroll", text: FLOW },
};

it("a diagram is its source, whole and plain, when the file that shows such blocks cannot be fetched", async () => {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: [diagram] }) });
  const { container } = open(`/shared/${secret}`);
  // Nothing stays in the place of what was on its way: the block is what it was typed as.
  await waitFor(() => expect(container.querySelector("pre code")).toHaveTextContent("flowchart"));
  expect(asked.times).toBe(1);
  expect(container.querySelector("pre code")?.textContent).toBe(FLOW);
  expect(container.querySelector("[aria-busy]")).toBeNull();
  expect(container.querySelector("article [role=status], article [role=alert]")).toBeNull();
  expect(pictures()).toEqual([]);
});

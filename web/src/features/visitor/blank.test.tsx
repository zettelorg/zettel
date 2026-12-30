import { waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { pictures } from "@/test/diagrams";
import { frames } from "@/test/frames";

import { open, S, secret, shared } from "./testing";

/** How often the file that shows a diagram or HTML was asked for. */
const asked = vi.hoisted(() => ({ times: 0 }));

vi.mock("@/features/blocks/shownParts", (original) => {
  asked.times += 1;
  return original();
});

const BLANK = "  \n";

const blocks: PublicBlock[] = [
  { indent: 0, content: { type: "code", language: "mermaid", long_lines: "scroll", text: BLANK } },
  { indent: 0, content: { type: "html", height: 300, text: BLANK } },
];

// By itself in this file: once what shows a block has come, nobody can tell who asked for it.
it("a diagram and an HTML block without a source are code, and nothing is fetched to show them", async () => {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks }) });
  const { container } = open(`/shared/${secret}`);
  await waitFor(() => expect(container.querySelectorAll("pre code")).toHaveLength(2));
  expect(asked.times).toBe(0);
  expect(container.querySelector("[role=status]")).toBeNull();
  expect(pictures()).toEqual([]);
  expect(frames()).toEqual([]);
});

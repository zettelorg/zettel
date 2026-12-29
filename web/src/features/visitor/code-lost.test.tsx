import { waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";

import { open, S, secret, shared } from "./testing";

/** How often the file that reads code was asked for. It never comes. */
const asked = vi.hoisted(() => ({ times: 0 }));

vi.mock("@/ui/shown/code/tokenizer", () => {
  asked.times += 1;
  throw new Error("The file did not come");
});

const RUST = "fn main() {}";

const block: PublicBlock = { indent: 0, content: { type: "code", language: "rust", text: RUST } };

it("code stays as it was typed, and nothing is said, when what reads it cannot be fetched", async () => {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: [block] }) });
  const { container } = open(`/shared/${secret}`);
  await waitFor(() => expect(asked.times).toBeGreaterThan(0));
  // A failure that nobody caught would fail this run by itself. The code is there, as it was typed.
  await waitFor(() => expect(container.querySelector("pre code")).toHaveTextContent(RUST));
  expect(container.querySelector("pre code span")).toBeNull();
  expect(container.querySelector("article [role=status], article [role=alert]")).toBeNull();
});

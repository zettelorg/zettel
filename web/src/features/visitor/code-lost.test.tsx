import { waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";

import { open, S, secret, shared } from "./testing";

/** How the worker that reads code is not to be had, and how often it was asked for. */
const worker = vi.hoisted(() => {
  const state: { lacks: "workers" | "its file"; asked: number } = { lacks: "workers", asked: 0 };
  return state;
});

vi.mock("@/ui/shown/code/spawn", () => ({
  spawn: () => {
    worker.asked += 1;
    if (worker.lacks === "workers") throw new Error("No workers here");
    return {
      post: () => undefined,
      listen: (_on: unknown, failed: () => void) => {
        queueMicrotask(failed);
      },
      close: () => undefined,
    };
  },
}));

const RUST = "fn main() {}";

const block: PublicBlock = {
  indent: 0,
  content: { type: "code", language: "rust", long_lines: "scroll", text: RUST },
};

beforeEach(() => {
  worker.asked = 0;
});

describe("code stays as it was typed, and nothing is said,", () => {
  it.each(["workers", "its file"] as const)("when what reads it has no %s", async (lacks) => {
    worker.lacks = lacks;
    mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: [block] }) });
    const { container } = open(`/shared/${secret}`);
    await waitFor(() => expect(worker.asked).toBeGreaterThan(0));
    // A failure that nobody caught would fail this run by itself. The code is there, as it was typed.
    await waitFor(() => expect(container.querySelector("pre code")).toHaveTextContent(RUST));
    expect(container.querySelector("pre code span")).toBeNull();
    expect(container.querySelector("article [role=status], article [role=alert]")).toBeNull();
  });
});

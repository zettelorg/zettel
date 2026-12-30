import { waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";

import { open, S, secret, shared } from "./testing";

/** How often the worker that reads code was started. */
const asked = vi.hoisted(() => ({ times: 0 }));

vi.mock("@/ui/shown/code/spawn", async () => {
  const { spawn } = await import("@/test/code-reader");
  return {
    spawn: () => {
      asked.times += 1;
      return spawn();
    },
  };
});

const code = (language: string | null, text: string): PublicBlock => ({
  indent: 0,
  content: { type: "code", language, long_lines: "scroll", text },
});

// By itself in this file: once the worker is there, it reads all code that comes.
it("code in no language, or in one without a grammar, starts no worker; the first code that can be read does", async () => {
  const blocks = [code(null, "a = 1"), code("klingon", "a = 1")];
  let served = blocks;
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: served }) });
  const first = open(`/shared/${secret}`);
  await waitFor(() => expect(first.container.querySelectorAll("pre code")).toHaveLength(2));
  expect(asked.times).toBe(0);
  first.unmount();

  served = [...blocks, code("python", "a = 1")];
  const { container } = open(`/shared/${secret}`);
  await waitFor(() => expect(container.querySelector("pre code span")).not.toBeNull());
  expect(asked.times).toBe(1);
});

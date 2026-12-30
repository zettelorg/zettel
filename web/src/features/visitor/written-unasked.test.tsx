import { waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";

import { open, S, secret, shared } from "./testing";

/** How often the file that shows code and HTML as the editor does was asked for. */
const asked = vi.hoisted(() => ({ times: 0 }));

vi.mock("@/features/blocks/written", (original) => {
  asked.times += 1;
  return original();
});

const code = (language: string | null, text: string): PublicBlock => ({
  indent: 0,
  content: { type: "code", language, long_lines: "scroll", text },
});

const line: PublicBlock = {
  indent: 0,
  content: { type: "paragraph", text: [{ type: "text", text: "Plain words", marks: [] }] },
};

// By itself in this file: once the file has come, nobody can tell who asked for it.
it("a text without HTML and without code in a language fetches nothing to show them; the first such block does", async () => {
  let served = [line, code(null, "a = 1")];
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: served }) });
  const first = open(`/shared/${secret}`);
  await waitFor(() => expect(first.container.querySelector("pre code")).toHaveTextContent("a = 1"));
  expect(asked.times).toBe(0);
  first.unmount();

  served = [line, code("klingon", "a = 1")];
  const { container } = open(`/shared/${secret}`);
  await waitFor(() => expect(asked.times).toBe(1));
  expect(container.querySelector("pre code")).toHaveTextContent("a = 1");
});

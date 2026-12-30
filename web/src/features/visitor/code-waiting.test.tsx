import { act, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { held, latest } from "@/test/held-reader";
import type { Answer, Wanted } from "@/ui/shown/code/protocol";
import { tokenize } from "@/ui/shown/code/tokenizer";
import type { FromWorker, ToWorker } from "@/ui/shown/worker/port";

import { open, S, secret, shared } from "./testing";

// The worker reads code when the test says so.
vi.mock("@/ui/shown/code/spawn", () => import("@/test/held-reader"));

const RUST = 'fn main() {\n    let name = "Ana";\n}';

const block: PublicBlock = {
  indent: 0,
  content: { type: "code", language: "rust", long_lines: "scroll", text: RUST },
};

const say = (said: FromWorker<Answer>) =>
  act(() => {
    latest().say(said);
  });

it("code is as it was typed while the worker has it, and the same text in the same place when its pieces come", async () => {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks: [block] }) });
  const { container } = open(`/shared/${secret}`);
  const work: ToWorker<Wanted> = { is: "work", wanted: { grammar: "rust", code: RUST } };
  await waitFor(() => expect(held.map(({ given }) => given)).toEqual([[work]]));
  const plain = container.querySelector("pre code");
  expect(plain?.textContent).toBe(RUST);
  expect(plain?.querySelector("span")).toBeNull();

  say({ is: "begun" });
  expect(plain?.querySelector("span")).toBeNull();
  say({ is: "done", done: tokenize("rust", RUST) });
  await waitFor(() => expect(container.querySelector("pre code span.tok-keyword")).not.toBeNull());
  // The element that had the code plain has it in colours now: nothing was put in its place.
  expect(container.querySelector("pre code")).toBe(plain);
  expect(plain?.textContent).toBe(RUST);
});

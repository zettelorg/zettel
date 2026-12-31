import { expect, it } from "vitest";

import { testId } from "@/test/ids";

import { lookFor } from "./use-comments";

const thread = testId("ThreadId", 1);
const other = testId("ThreadId", 2);
const nothing = { is: "nothing" } as const;

it("lets only words stand out whose thread the server has listed as open for this person", () => {
  const known = { is: "all", open: new Set([thread]) } as const;
  expect(lookFor(thread, known, nothing)).toBe("open");
  // Resolved, deleted, or of another page: the text can have its mark, and the list has it not.
  expect(lookFor(other, known, nothing)).toBe("quiet");
  expect(lookFor(thread, { is: "asked" }, nothing)).toBe("quiet");
});

it("does not hide a thread that the list has not come to, or that could not be read", () => {
  expect(lookFor(other, { is: "partly", open: new Set([thread]) }, nothing)).toBe("open");
});

it("shows the words of the thread that is read, whatever its state is, and of no other", () => {
  const doing = { is: "reading", thread: other } as const;
  const known = { is: "all", open: new Set([thread]) } as const;
  expect(lookFor(other, known, doing)).toBe("read");
  expect(lookFor(thread, known, doing)).toBe("open");
});

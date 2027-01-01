import { expect, it } from "vitest";

import { testBlockId } from "@/test/ids";

import { mentionHash, mentionIn } from "./mention-link";

it("names a mention in an address, and reads nothing else as one", () => {
  const id = testBlockId("r12-3.4_x");
  expect(mentionIn(mentionHash(id))).toBe(id);
  expect(new URL(`http://notes.test/#${mentionHash(id)}`).hash).toBe(`#${mentionHash(id)}`);
  for (const other of ["", "mention=", "mention=%", "mention=a b", "thread=m-1", "m-1"]) {
    expect(mentionIn(other), other).toBeNull();
  }
});

import { expect, it } from "vitest";

import { eraseStored } from "@/lib/storage";

import { markSignedOut, signedOutHere } from "./signed-out";

it("is noted for every tab of the browser, until what the person left behind is erased", () => {
  expect(signedOutHere()).toBe(false);

  markSignedOut();
  // Another tab reads the same storage.
  expect(window.localStorage.getItem("zettel:signed-out")).not.toBeNull();
  expect(signedOutHere()).toBe(true);

  // Signing in makes the browser the new person's, which erases everything under the prefix.
  eraseStored();
  expect(signedOutHere()).toBe(false);
});

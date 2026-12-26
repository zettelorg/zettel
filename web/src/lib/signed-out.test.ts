import { expect, it } from "vitest";

import { clearSignedOut, markSignedOut, signedOutHere } from "./signed-out";
import { eraseStored } from "./storage";

it("is noted for every tab of the browser, until what the person left behind is erased", () => {
  expect(signedOutHere()).toBe(false);

  markSignedOut();
  // Another tab reads the same storage.
  expect(window.localStorage.getItem("zettel:signed-out")).not.toBeNull();
  expect(signedOutHere()).toBe(true);

  clearSignedOut();
  expect(signedOutHere()).toBe(false);
  markSignedOut();

  // Signing in makes the browser the new person's, which erases everything under the prefix.
  eraseStored();
  expect(signedOutHere()).toBe(false);
});

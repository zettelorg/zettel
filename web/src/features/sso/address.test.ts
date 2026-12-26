import { describe, expect, it } from "vitest";

import { readAddress } from "./address";
import { failureWords } from "./failures";

describe("what the sign-in page reads from its address", () => {
  it("is nothing on the plain page", () => {
    expect(readAddress("")).toEqual({
      failure: null,
      with: null,
      password: false,
      signedOut: false,
    });
  });

  it("ignores where to go afterwards, which the page is told itself", () => {
    expect(readAddress("?next=%2Fw%2Ffamily").failure).toBeNull();
  });

  it.each(["?password", "?password=", "?password=true", "?next=%2F&password"])(
    "reads %s as a wish for the password form",
    (search) => {
      expect(readAddress(search).password).toBe(true);
    },
  );

  it.each(["?signed_out", "?signed_out=true", "?next=%2Fw%2Ffamily&signed_out=true"])(
    "reads %s as just signed out",
    (search) => {
      expect(readAddress(search).signedOut).toBe(true);
    },
  );

  it("reads the provider to start at", () => {
    expect(readAddress("?with=oidc").with).toBe("oidc");
    expect(readAddress("?with=").with).toBeNull();
  });

  it("knows a failure by its word", () => {
    expect(readAddress("?sso=no_account").failure).toBe(failureWords("no_account"));
    expect(readAddress("?next=%2F&sso=expired").failure).toBe(failureWords("expired"));
  });

  it.each([
    "?sso=",
    "?sso=nonsense",
    "?sso=NO_ACCOUNT",
    "?sso=%3Cimg%20src%3Dx%20onerror%3Dalert(1)%3E",
    "?sso=constructor",
    "?sso=__proto__",
    "?sso=%22expired%22",
  ])("takes %s for a failure it has no word for", (search) => {
    expect(readAddress(search).failure).toBe(failureWords("anything else"));
  });
});

import { describe, expect, it } from "vitest";

import { safeNext } from "./local-path";

describe("safeNext", () => {
  it.each(["/w/family", "/w/family/settings/members?q=a%26b", "/w/family#x", "/", "/login-help"])(
    "keeps %j",
    (path) => {
      expect(safeNext(path)?.href).toBe(path);
    },
  );

  // Each of these would send someone who has just signed in to another site, or round in a circle.
  it.each([
    "https://evil.example",
    "//evil.example",
    "//",
    "///",
    "/\\evil.example",
    "/\t/evil.example",
    "/.//evil.example/x",
    "/x/..//evil.example/x",
    "/%2e//evil.example/x",
    "/./\\evil.example/x",
    "javascript:alert(1)",
    "w/family",
    "/login?next=/w/family",
    "/login/",
    "/Login",
    "/w/../login",
    "",
    undefined,
    ["/w/family"],
  ])("drops %j", (path) => {
    expect(safeNext(path)).toBeNull();
  });
});

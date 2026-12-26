import { describe, expect, it } from "vitest";

import { returnPath } from "./return-path";

// The examples of `a_return_path_stays_inside_the_app` in crates/api/src/text_tests.rs: what the
// server takes is passed on as it is, and what it would refuse becomes the start page.
describe("where a provider sends somebody back to", () => {
  it.each([
    "/",
    "/w/family",
    "/w/family/p/a.b..c-0190b2f07c3a7e4b9a510242ac120002?q=a%20b#h",
    "/account/security",
    "/admin/sso",
    `/w/${"a".repeat(497)}`,
  ])("keeps %s", (path) => {
    expect(returnPath(path)).toBe(path);
  });

  it.each([
    "",
    "w/family",
    "/w",
    "/login",
    "/api/x",
    "/web/x",
    "/W/family",
    "/?next=/w/family",
    "/no-workspace",
    "/connect",
    "https://evil.test",
    "https://evil.test/w/",
    "//evil.test",
    "//evil.test/w/",
    "/\\evil.test",
    "/w/\\evil.test",
    "/w//evil.test",
    "/w/x?next=//evil.test",
    "/w/../api",
    "/w/x/..",
    "/w/x/..?a",
    "/w/x/..#a",
    "/w/./x",
    "/w/%2e%2e/x",
    "/w/%2E./x",
    "/w/.%2e",
    "/w/x#.",
    `/w/${"a".repeat(498)}`,
  ])("goes to the start page instead of %s", (path) => {
    expect(returnPath(path)).toBe("/");
  });

  it("writes a title the way a browser sends it, which is all the server reads", () => {
    expect(returnPath("/w/family/p/café au lait-0190")).toBe(
      "/w/family/p/caf%C3%A9%20au%20lait-0190",
    );
  });
});

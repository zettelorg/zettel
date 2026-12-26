import { describe, expect, it } from "vitest";

import { asAddress } from "./address";

describe("text that is one address", () => {
  it.each([
    ["https://example.org/a?b=c#d", "https://example.org/a?b=c#d"],
    ["  http://example.org  ", "http://example.org"],
    ["www.example.org", "https://www.example.org"],
    ["example.org/path", "https://example.org/path"],
    ["sub.example.co.uk/a/b?c", "https://sub.example.co.uk/a/b?c"],
    ["ana@example.org", "mailto:ana@example.org"],
    ["mailto:ana@example.org", "mailto:ana@example.org"],
    ["tel:+4930123456", "tel:+4930123456"],
  ])("%s is %s", (text, address) => {
    expect(asAddress(text)).toBe(address);
  });

  it.each([
    "",
    "   ",
    "two words",
    "see https://example.org",
    "https://example.org and more",
    "javascript:alert(1)",
    "data:text/html,x",
    "file:///etc/passwd",
    "//example.org/x",
    "notes.txt",
    "example.org",
    "1.2.3",
    "v2.0/rc",
    "a@b",
    "https://",
  ])("%j is none", (text) => {
    expect(asAddress(text)).toBeNull();
  });

  it("takes a host alone from somebody who was asked for an address", () => {
    expect(asAddress("example.org", "typed")).toBe("https://example.org");
    expect(asAddress("not an address", "typed")).toBeNull();
    expect(asAddress("javascript:alert(1)", "typed")).toBeNull();
  });
});

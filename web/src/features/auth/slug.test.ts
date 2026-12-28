import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";

import { suggestSlug } from "./slug";

describe("the address suggested for a workspace's name", () => {
  // The same cases as `WorkspaceSlug::from_name` on the server, which names the first workspace.
  it.each([
    ["Smith Family!", "smith-family"],
    ["  Team   42  ", "team-42"],
    ["A--B__c", "a-b-c"],
    ["Ana's workspace", "ana-workspace"],
    ["The Smiths’s Café, Ben's", "the-smiths-caf-ben"],
    ["Rock'n'Roll, O'Sullivan's son", "rock-n-roll-o-sullivan-son"],
    ["Аня's workspace", "workspace"],
    ["Ärzte & Co", "rzte-co"],
    ["İstanbul \u212Aelvin", "stanbul-elvin"],
    ["日本語", "workspace"],
    ["", "workspace"],
    ["---", "workspace"],
    [`${"a".repeat(47)} b c`, "a".repeat(47)],
    [`${"a".repeat(46)} bcd`, `${"a".repeat(46)}-b`],
    ["x".repeat(60), "x".repeat(48)],
  ])("%j gives %j", (name, slug) => {
    expect(suggestSlug(name)).toBe(slug);
  });

  it("is always an address the server takes", () => {
    for (const name of ["Smith Family!", "日本語", "x".repeat(60), "-a-", "A"]) {
      expect(parseText("WorkspaceSlug", suggestSlug(name))).not.toBeNull();
    }
  });
});

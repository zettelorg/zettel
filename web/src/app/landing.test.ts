import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";
import { aPerson, aWorkspace } from "@/test/people";

import { landing, rememberWorkspace, safeNext } from "./landing";

const family = aWorkspace();
const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: "work" });

describe("landing", () => {
  it("is the first workspace, until another one was used", () => {
    const me = aPerson({ workspaces: [family, work] });
    expect(landing(me)).toEqual({ to: "/w/$slug", params: { slug: "family" } });
    rememberWorkspace(work);
    expect(landing(me)).toEqual({ to: "/w/$slug", params: { slug: "work" } });
  });

  it("is not a workspace the person has left", () => {
    rememberWorkspace(work);
    expect(landing(aPerson({ workspaces: [family] }))).toMatchObject({
      params: { slug: "family" },
    });
  });

  it("is a page of its own for someone in no workspace", () => {
    expect(landing(aPerson({ workspaces: [] }))).toEqual({ to: "/no-workspace" });
  });
});

describe("safeNext", () => {
  it.each(["/w/family", "/w/family/settings/members?q=a%26b", "/"])("keeps %j", (path) => {
    expect(safeNext(path)).toBe(path);
  });

  // Each of these would send someone who has just signed in to another site, or round in a circle.
  it.each([
    "https://evil.example",
    "//evil.example",
    "/\\evil.example",
    "/\t/evil.example",
    "javascript:alert(1)",
    "w/family",
    "/login?next=/w/family",
    "",
    undefined,
    ["/w/family"],
  ])("drops %j", (path) => {
    expect(safeNext(path)).toBeNull();
  });
});

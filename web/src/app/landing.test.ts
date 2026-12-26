import { describe, expect, it } from "vitest";

import { testId, testSlug } from "@/test/ids";
import { aPerson, aWorkspace } from "@/test/people";

import { landing, rememberWorkspace } from "./landing";

const family = aWorkspace();
const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });

describe("landing", () => {
  it("is the first workspace, until another one was used", () => {
    const me = aPerson({ workspaces: [family, work] });
    expect(landing(me)).toEqual({ to: "/w/$slug", params: { slug: "family" } });
    rememberWorkspace(work);
    expect(landing(me)).toEqual({ to: "/w/$slug", params: { slug: testSlug("work") } });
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

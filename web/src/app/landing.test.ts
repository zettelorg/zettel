import { describe, expect, it } from "vitest";

import { runErasers } from "@/lib/erasers";
import { INSTALLED_QUERY } from "@/lib/installed";
import { readStored, writeStored } from "@/lib/storage";
import { setMediaQuery } from "@/test/dom";
import { testId, testSlug } from "@/test/ids";
import { aPerson, aWorkspace } from "@/test/people";

import { landing, placeLeft, rememberPlace, rememberWorkspace } from "./landing";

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

describe("the place that the installed app was left at", () => {
  const me = aPerson({ workspaces: [family, work] });

  it("is the screen that the shell showed last, the next time the app is opened", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    rememberPlace("/w/work/p/plan-0123?view=1#part");
    expect(readStored("last-place")).toBe("/w/work/p/plan-0123?view=1#part");
    // The app is under way: `/` is the start now, as for a screen that failed and says "go to the start".
    expect(placeLeft(me)).toBeNull();

    // A window that is opened anew has shown nothing yet.
    await runErasers();
    expect(placeLeft(me)?.href).toBe("/w/work/p/plan-0123?view=1#part");
    writeStored("last-place", "/account/security");
    expect(placeLeft(me)?.href).toBe("/account/security");
  });

  it("is not kept in a browser, and none that was kept is opened there", () => {
    rememberPlace("/w/work/trash");
    expect(readStored("last-place")).toBeNull();
    writeStored("last-place", "/w/work/trash");
    expect(placeLeft(me)).toBeNull();
  });

  it.each([
    ["a workspace the person has left", "/w/garden/p/beds-0123"],
    ["the start itself", "/"],
    ["the page for someone in no workspace", "/no-workspace"],
    ["the sign-in page", "/login?next=/w/work"],
    ["the server's own pages, which not everybody may open", "/admin/users"],
    ["another site", "//example.org/w/work"],
    ["something that is no address", "w/work"],
  ])("is not %s", (_what, place) => {
    setMediaQuery(INSTALLED_QUERY, true);
    writeStored("last-place", place);
    expect(placeLeft(me)).toBeNull();
    expect(landing(me)).toEqual({ to: "/w/$slug", params: { slug: "family" } });
  });
});

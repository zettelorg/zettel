import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { WorkspaceRole } from "@/api/types";
import { listOf } from "@/test/lists";
import { aWorkspace } from "@/test/people";
import { family } from "@/test/sharing";
import { W } from "@/test/workspace";

import { aComment, aThread, ben, field, openPlan, thread, threadServer } from "./testing";

// jsdom lays nothing out, so nothing scrolls there.
Object.assign(Element.prototype, { scrollIntoView: () => undefined });

/** Opens the page as somebody of this role, and types "@" for a new comment. */
async function mention(role: WorkspaceRole) {
  const asked = aThread(1, [aComment(1, ben, "Is that the 14th?")]);
  const { user, api } = await openPlan(threadServer([asked]), {
    me: { workspaces: [aWorkspace({ role })] },
    more: { [`GET ${W}/members`]: () => listOf(family) },
  });
  await thread(/^Comment by Ben/);
  await user.click(await screen.findByRole("button", { name: "Add a comment…" }));
  await waitFor(async () => expect(await field("Add a comment")).toHaveFocus());
  await user.keyboard("@");
  const people = await screen.findByRole("group", { name: "People" });
  return { user, api, names: () => [...people.children].slice(1).map((one) => one.textContent) };
}

describe("whom @ offers in a comment", () => {
  it("is every member of the workspace, as the server lists them", async () => {
    const { names, user } = await mention("member");
    expect(names()).toEqual([
      "@Anaana@example.org",
      "@Benben@example.org",
      "@Cycy@example.org",
      "@Gusgus@example.org",
    ]);
    await user.keyboard("cy{Enter}");
    expect(await field("Add a comment")).toHaveTextContent("@Cy");
  });

  it("is for a guest nobody but themselves and who is named on the page: the server lists nobody", async () => {
    const { names, api } = await mention("guest");
    expect(names()).toEqual(["@Ana", "@Ben"]);
    expect(api.calls(`GET ${W}/members`)).toHaveLength(0);
  });
});

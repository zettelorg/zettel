import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Group, WorkspaceRole } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { renderApp } from "@/test/render-app";

import { aGroup } from "../test-data";
import { ana, cy, path, row, serve, W } from "./groups-setup";

const REMOVE = `DELETE ${W}/groups/{group_id}/members/{user_id}`;

/** The provider has put Ana in. Somebody had put Cy in before. */
const filled: Group = aGroup({
  member_ids: [ana, cy],
  filling: { by: "provider", by_hand_ids: [cy] },
});

function openPage(role: WorkspaceRole, more: MockHandlers = {}) {
  const user = userEvent.setup();
  const served = serve(role, more);
  served.change([filled]);
  renderApp(path);
  return { user, ...served };
}

async function openMembers(role: WorkspaceRole, more: MockHandlers = {}) {
  const page = openPage(role, more);
  await page.user.click(await screen.findByRole("button", { name: "Members of Design" }));
  return { ...page, dialog: await screen.findByRole("dialog", { name: "Members of Design" }) };
}

describe("a group that the sign-in provider fills", () => {
  it("says so, and offers an admin no change of it", async () => {
    openPage("admin");
    expect(await row("Design")).toHaveTextContent("2 members, filled by the sign-in provider");
    expect(screen.queryByRole("button", { name: "Actions for Design" })).not.toBeInTheDocument();
  });

  it("lets nobody be put in and anybody be taken out, and says who may come back", async () => {
    const { dialog } = await openMembers("admin");
    expect(dialog).toHaveTextContent("It never takes out whoever was put in by hand before.");
    expect(dialog).toHaveTextContent(
      "when they sign in there, or within minutes if this server asks the provider again.",
    );
    expect(dialog).toHaveTextContent(
      "Whoever is still in the group at the provider comes back within minutes, or when they next sign in, so take them out there first.",
    );
    expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
    const buttons = await within(dialog).findAllByRole("button", { name: /^Take / });
    expect(buttons.map((button) => button.getAttribute("aria-label"))).toEqual([
      "Take Ana out of Design",
      "Take Cy out of Design",
    ]);
  });

  it("offers a member no change at all", async () => {
    const { dialog } = await openMembers("member");
    expect(await within(dialog).findByText("Cy")).toBeInTheDocument();
    const [byRule, byHand] = within(dialog).getAllByRole("listitem");
    expect(byRule).toHaveTextContent("put in by the sign-in provider");
    expect(byHand).toHaveTextContent("put in by hand before");
    expect(within(dialog).queryByRole("button", { name: /^Take / })).not.toBeInTheDocument();
  });

  it("takes somebody out at once, and back in if the server refuses", async () => {
    const { user, dialog } = await openMembers("admin", {
      [REMOVE]: () => apiFailure("forbidden"),
    });
    await user.click(await within(dialog).findByRole("button", { name: "Take Cy out of Design" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Cy was not removed from Design. Mocked forbidden",
    );
    expect(
      within(dialog).getByRole("button", { name: "Take Cy out of Design" }),
    ).toBeInTheDocument();
  });

  it("does not show somebody any more who was taken out", async () => {
    const { user, dialog, change } = await openMembers("admin", {
      [REMOVE]: () => {
        change([{ ...filled, member_ids: [ana], filling: { by: "provider", by_hand_ids: [] } }]);
        return { afterwards: "may_come_back" };
      },
    });
    await user.click(await within(dialog).findByRole("button", { name: "Take Cy out of Design" }));
    await waitFor(() => expect(within(dialog).queryByText("Cy")).not.toBeInTheDocument());
    expect(within(dialog).getByText("Ana")).toBeInTheDocument();
  });

  // The page was open when the server got the rule.
  it("says why a name is refused that was typed before", async () => {
    const { user, change } = openPage("admin", {
      [`PATCH ${W}/groups/{group_id}`]: () => apiFailure("conflict"),
    });
    change([aGroup()]);
    await user.click(await screen.findByRole("button", { name: "Actions for Design" }));
    await user.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "ers{Enter}");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "The sign-in provider fills this group now, so nobody can rename or delete it here, or add somebody.",
    );
  });
});

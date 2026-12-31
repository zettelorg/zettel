import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import type { AdminWorkspace } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { daysFromNow, testId, testSlug } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { room } from "./workspaces";

const garden: AdminWorkspace = {
  id: testId("WorkspaceId", 7),
  name: "Garden",
  slug: testSlug("garden"),
  made_by: { user_id: testId("UserId", 2), display_name: "Ben" },
  created_at: daysFromNow(-3),
  members: 1,
  files_mib: 1536,
};
const old: AdminWorkspace = { ...garden, id: testId("WorkspaceId", 8), name: "Old", made_by: null };

async function open() {
  let all = [garden, old];
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/workspaces": () => listOf(all),
  });
  renderApp("/admin/workspaces");
  const table = await screen.findByRole("table", { name: "Workspaces on this server" });
  const user = userEvent.setup();
  await user.click(within(table).getByRole("button", { name: "Actions for Garden" }));
  await user.click(await screen.findByRole("menuitem", { name: "Delete workspace…" }));
  const dialog = await screen.findByRole("dialog", { name: "Delete Garden for everyone?" });
  const gone = () => {
    all = [old];
    return null;
  };
  return { api, user, table, gone, dialog: within(dialog) };
}

it("lists who made each workspace and how large it is", async () => {
  const { table } = await open();
  const [, first, second] = within(table).getAllByRole("row", { hidden: true });
  expect(first).toHaveTextContent(/Garden.*\/w\/garden.*Ben.*1 member.*1\.5 GiB/);
  expect(second).toHaveTextContent(/Old.*Nobody knows/);
  expect([room(0), room(1023), room(20_480)]).toEqual(["0 MiB", "1023 MiB", "20 GiB"]);
});

it("deletes one once its address was typed", async () => {
  const { api, user, dialog, gone } = await open();
  api.mock({ "DELETE /api/admin/workspaces/{workspace_id}": gone });
  const button = dialog.getByRole("button", { name: "Delete workspace" });
  expect(button).toBeDisabled();
  await user.type(dialog.getByLabelText("Type garden to confirm"), "garden");
  await user.click(button);
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  expect(api.calls("DELETE /api/admin/workspaces/{workspace_id}")).toEqual([
    { path: { workspace_id: garden.id }, query: { confirm: "garden" }, body: null },
  ]);
  expect(screen.queryByText("Garden")).not.toBeInTheDocument();
});

it("says so in the dialog when it could not be deleted", async () => {
  const { api, user, dialog } = await open();
  api.mock({
    "DELETE /api/admin/workspaces/{workspace_id}": () =>
      apiFailure("bad_request", { message: "no" }),
  });
  await user.type(dialog.getByLabelText("Type garden to confirm"), "garden");
  await user.click(dialog.getByRole("button", { name: "Delete workspace" }));
  expect(await dialog.findByRole("alert")).toHaveTextContent("No");
});

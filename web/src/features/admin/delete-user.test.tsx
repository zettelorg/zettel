import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { LeftWorkspace } from "@/api/types";
import { testId, testSlug } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { act, ana, ben, cy, dee, path, serve } from "./users-setup";

const DELETION = "GET /api/admin/users/{user_id}/deletion";
const DELETE = "DELETE /api/admin/users/{user_id}";

const garden: LeftWorkspace = {
  id: testId("WorkspaceId", 2),
  name: "Garden",
  slug: testSlug("garden"),
  after: "goes",
};

async function ask(user: UserEvent, name: string) {
  await act(user, name, "Delete account…");
  return screen.findByRole("dialog", { name: `Delete the account of ${name}?` });
}

const press = (dialog: HTMLElement) =>
  within(dialog).getByRole("button", { name: "Delete account" });

describe("deleting the account of somebody else", () => {
  it("offers to disable it instead, says what goes, and takes it off the list", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      [DELETION]: () => ({ workspaces: [garden] }),
      [DELETE]: () => {
        change([ana, cy, dee]);
        return null;
      },
    });
    renderApp(path);
    const dialog = await ask(user, "Ben");
    expect(dialog).toHaveTextContent("If you may want it back, disable it instead.");
    expect(dialog).toHaveTextContent("Those that they shared with somebody stay.");
    expect(await within(dialog).findByText("Garden")).toBeInTheDocument();
    await user.click(press(dialog));
    await waitFor(() => expect(screen.queryByRole("row", { name: /^Ben/ })).toBeNull());
    expect(api.calls(DELETE).map((call) => call.path)).toEqual([{ user_id: ben.id }]);
  });

  it("says nothing of disabling one that is, and is not possible while an owner is missing", async () => {
    const user = userEvent.setup();
    serve({ [DELETION]: () => ({ workspaces: [{ ...garden, after: "needs_owner" }] }) });
    renderApp(path);
    const dialog = await ask(user, "Cy");
    expect(dialog).not.toHaveTextContent("disable it instead");
    expect(await within(dialog).findByText(/They are its only owner/)).toBeInTheDocument();
    expect(press(dialog)).toBeDisabled();
  });
});

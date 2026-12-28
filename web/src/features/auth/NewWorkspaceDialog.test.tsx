import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId, testSlug } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { emptySettings } from "@/test/settings";

const smiths = aWorkspace({
  id: testId("WorkspaceId", 7),
  name: "Smith Family",
  slug: testSlug("smith-family"),
  role: "owner",
});

const create = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(await screen.findByRole("button", { name: /^Family, switch workspace/ }));
  await user.click(await screen.findByRole("menuitem", { name: "New workspace…" }));
};

/** From the pages of the account, which ask for little else. */
async function openDialog() {
  const user = userEvent.setup();
  const api = mockApi({ ...emptySettings, "GET /api/session": () => signedIn() });
  const app = renderApp("/account/profile");
  await create(user);
  const dialog = await screen.findByRole("dialog", { name: "New workspace" });
  return { ...app, api, user, dialog: within(dialog) };
}

describe("the dialog for a new workspace", () => {
  it("makes the address follow the name until somebody edits it", async () => {
    const { user, dialog } = await openDialog();
    const name = dialog.getByLabelText("Name");
    const address = dialog.getByLabelText("Address");

    await user.type(name, "Smith Family!");
    expect(address).toHaveValue("smith-family");

    await user.clear(address);
    await user.type(address, "The Smiths");
    expect(address).toHaveValue("the-smiths");
    await user.type(name, " of Fernhill");
    expect(address).toHaveValue("the-smiths");

    // Emptied, it stays empty: it is theirs to type now.
    await user.clear(address);
    expect(address).toHaveValue("");
  });

  it("sends name and address, opens the workspace, and asks afterwards how many more may be made", async () => {
    const { api, user, dialog, router } = await openDialog();
    api.mock({ "POST /api/workspaces": () => smiths });
    await user.type(dialog.getByLabelText("Name"), " Smith Family ");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
    expect(api.calls("POST /api/workspaces")).toEqual([
      { path: null, query: {}, body: { name: "Smith Family", slug: "smith-family" } },
    ]);
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(2));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("says that an address is taken next to the address, and keeps the dialog open", async () => {
    const { api, user, dialog } = await openDialog();
    api.mock({ "POST /api/workspaces": () => apiFailure("slug_taken") });
    await user.type(dialog.getByLabelText("Name"), "Family");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));

    const address = dialog.getByLabelText("Address");
    await waitFor(() => expect(address).toBeInvalid());
    expect(address).toHaveAccessibleDescription(/This address is taken\. Choose another one\./);
    expect(address).toHaveFocus();
    expect(dialog.getByLabelText("Name")).toBeValid();
    expect(dialog.getByLabelText("Name")).toHaveValue("Family");
  });

  it("shows what the server says about the name next to the name", async () => {
    const { api, user, dialog } = await openDialog();
    api.mock({
      "POST /api/workspaces": () =>
        apiFailure("bad_request", { field: "name", message: "is too long" }),
    });
    await user.type(dialog.getByLabelText("Name"), "Family");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    await waitFor(() => expect(dialog.getByLabelText("Name")).toBeInvalid());
    expect(dialog.getByLabelText("Name")).toHaveAccessibleDescription(/Is too long/);
  });

  it.each([
    ["-family", /Start and end the address with a letter or a digit\./],
    ["family-", /Start and end the address with a letter or a digit\./],
    ["", /Give the workspace an address\./],
  ])("refuses the address %j before it bothers the server", async (typed, message) => {
    const { api, user, dialog } = await openDialog();
    api.mock({ "POST /api/workspaces": () => smiths });
    await user.type(dialog.getByLabelText("Name"), "Family");
    await user.clear(dialog.getByLabelText("Address"));
    if (typed !== "") await user.type(dialog.getByLabelText("Address"), typed);
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    expect(dialog.getByLabelText("Address")).toHaveAccessibleDescription(message);
    expect(api.calls("POST /api/workspaces")).toEqual([]);
  });

  it("asks for a name", async () => {
    const { api, user, dialog } = await openDialog();
    api.mock({ "POST /api/workspaces": () => smiths });
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    expect(dialog.getByLabelText("Name")).toHaveAccessibleDescription(
      /Give the workspace a name\./,
    );
    expect(api.calls("POST /api/workspaces")).toEqual([]);
  });

  it("stays open and busy until the server has answered, and cannot be sent twice", async () => {
    const answer = deferred();
    const { api, user, dialog, router } = await openDialog();
    api.mock({
      "POST /api/workspaces": async () => {
        await answer.promise;
        return smiths;
      },
    });
    await user.type(dialog.getByLabelText("Name"), "Smith Family");
    const create = dialog.getByRole("button", { name: "Create workspace" });
    await user.click(create);
    await waitFor(() => expect(create).toHaveAttribute("aria-busy", "true"));
    await user.click(create);
    expect(api.calls("POST /api/workspaces")).toHaveLength(1);
    expect(router.state.location.pathname).toBe("/account/profile");

    answer.resolve();
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
  });

  it.each([
    ["workspace_limit", /as many workspaces as one person can have here/],
    ["workspaces_by_admins", /only its admins make workspaces/],
  ] as const)("says what to do after %s, and asks what is true now", async (code, words) => {
    const { api, user, dialog } = await openDialog();
    api.mock({ "POST /api/workspaces": () => apiFailure(code) });
    await user.type(dialog.getByLabelText("Name"), "Family");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    expect(await dialog.findByRole("alert")).toHaveTextContent(words);
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(2));
  });

  it("is left by Cancel, with nothing made", async () => {
    const { api, user, dialog } = await openDialog();
    await user.type(dialog.getByLabelText("Name"), "Family");
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.calls("POST /api/workspaces")).toEqual([]);

    // Opened again, it starts empty.
    await create(user);
    const again = within(await screen.findByRole("dialog", { name: "New workspace" }));
    expect(again.getByLabelText("Name")).toHaveValue("");
  });
});

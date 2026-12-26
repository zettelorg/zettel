import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { leaveFor } from "@/lib/leave";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId, testSlug } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const nowhere = (admin: boolean) => () =>
  signedIn({ workspaces: [], instance_role: admin ? "admin" : "user" });
const smiths = aWorkspace({
  id: testId("WorkspaceId", 7),
  name: "Smith Family",
  slug: testSlug("smith-family"),
  role: "owner",
});

async function open(admin: boolean) {
  const api = mockApi({ "GET /api/session": nowhere(admin) });
  const app = renderApp("/no-workspace");
  await screen.findByRole("heading", { level: 1, name: "You are in no workspace yet" });
  return { ...app, api, user: userEvent.setup() };
}

async function openDialog() {
  const app = await open(true);
  await app.user.click(screen.getByRole("button", { name: "Create a workspace" }));
  const dialog = await screen.findByRole("dialog", { name: "New workspace" });
  return { ...app, dialog: within(dialog) };
}

describe("someone who is in no workspace", () => {
  it("is told how to get into one, and who they are signed in as", async () => {
    await open(false);
    expect(screen.getByRole("main")).toContainElement(screen.getByRole("heading", { level: 1 }));
    expect(screen.getByText(/Ask a member of a workspace for an invite link/)).toBeInTheDocument();
    expect(screen.getByText(/ana@example\.org/)).toBeInTheDocument();
    // Only admins of the server make workspaces.
    expect(screen.queryByRole("button", { name: "Create a workspace" })).not.toBeInTheDocument();
  });

  it("can sign out, which says so only once the server agreed", async () => {
    const { api, user } = await open(false);
    api.mock({ "POST /api/auth/logout": () => null });
    await user.click(screen.getByRole("button", { name: "Sign out" }));
    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/login?signed_out"));
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
  });
});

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

  it("sends name and address, and opens the workspace without asking who is signed in", async () => {
    const { api, user, dialog, router } = await openDialog();
    api.mock({ "POST /api/workspaces": () => smiths });
    await user.type(dialog.getByLabelText("Name"), " Smith Family ");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
    expect(api.calls("POST /api/workspaces")).toEqual([
      { path: null, query: {}, body: { name: "Smith Family", slug: "smith-family" } },
    ]);
    expect(api.calls("GET /api/session")).toHaveLength(1);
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
    expect(router.state.location.pathname).toBe("/no-workspace");

    answer.resolve();
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
  });

  it("leaves someone who gave up during a slow answer where they are, and says what they have now", async () => {
    const answer = deferred();
    const { api, user, dialog, router } = await openDialog();
    api.mock({
      "POST /api/workspaces": async () => {
        await answer.promise;
        return smiths;
      },
    });
    await user.type(dialog.getByLabelText("Name"), "Smith Family");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    await waitFor(() => expect(api.calls("POST /api/workspaces")).toHaveLength(1));
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    answer.resolve();

    expect(
      await screen.findByRole("heading", { level: 1, name: "You are in Smith Family" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Smith Family" })).toHaveAttribute(
      "href",
      "/w/smith-family",
    );
    expect(router.state.location.pathname).toBe("/no-workspace");
  });

  it("is left by Cancel, with nothing made", async () => {
    const { api, user, dialog } = await openDialog();
    await user.type(dialog.getByLabelText("Name"), "Family");
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.calls("POST /api/workspaces")).toEqual([]);

    // Opened again, it starts empty.
    await user.click(screen.getByRole("button", { name: "Create a workspace" }));
    expect(await screen.findByLabelText("Name")).toHaveValue("");
  });
});

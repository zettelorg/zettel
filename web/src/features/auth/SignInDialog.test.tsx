import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { leaveFor } from "@/lib/leave";
import { readStored, writeStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId, testSlug } from "@/test/ids";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { emptySettings } from "@/test/settings";
import { passwordOnly } from "@/test/sign-in";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const admin = () => signedIn({ workspaces: [], instance_role: "admin" });
const garden = aWorkspace({
  id: testId("WorkspaceId", 4),
  name: "Garden",
  slug: testSlug("garden"),
});

/** Ana is making a workspace, on a page that stands outside the shell, when the server says that her session has ended. */
async function sessionEndsWhileWriting() {
  const user = userEvent.setup();
  const api = mockApi({
    "GET /api/auth/methods": passwordOnly,
    "GET /api/session": admin,
    "POST /api/workspaces": () => apiFailure("unauthenticated"),
  });
  const app = renderApp("/no-workspace");
  await user.clear(await screen.findByLabelText("Workspace name"));
  await user.type(screen.getByLabelText("Workspace name"), "Garden");
  await user.click(screen.getByRole("button", { name: "Create workspace" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Sign in again" }));
  // The form comes once the server has said which ways in it has.
  await dialog.findByLabelText("Password");
  return { ...app, api, user, dialog };
}

describe("the sign-in dialog", () => {
  it("opens above the page, which keeps what was typed into it", async () => {
    const { dialog } = await sessionEndsWhileWriting();
    expect(dialog.getByText(/Your session has ended/)).toBeInTheDocument();
    // Below the dialog, and out of reach until it is closed.
    expect(screen.getByLabelText("Workspace name")).toHaveValue("Garden");
    expect(screen.getByRole("heading", { level: 1, hidden: true })).toHaveTextContent(
      "You are in no workspace yet",
    );
    // The failure is the dialog's to tell, not also the form's.
    expect(screen.queryByText(/mocked unauthenticated/i)).not.toBeInTheDocument();
  });

  it("knows the address and waits for the password", async () => {
    const { dialog } = await sessionEndsWhileWriting();
    expect(dialog.getByLabelText("Email address")).toHaveValue("ana@example.org");
    await waitFor(() => expect(dialog.getByLabelText("Password")).toHaveFocus());
    expect(dialog.getByLabelText("Password")).toHaveAttribute("autocomplete", "current-password");
  });

  it("waits for the password the second time too, when the form is there at once", async () => {
    const { user, dialog } = await sessionEndsWhileWriting();
    await waitFor(() => expect(dialog.getByLabelText("Password")).toHaveFocus());
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Sign in again" })).not.toBeInTheDocument(),
    );

    await user.click(screen.getByRole("button", { name: "Create workspace" }));
    const again = within(await screen.findByRole("dialog", { name: "Sign in again" }));
    await waitFor(() => expect(again.getByLabelText("Password")).toHaveFocus());
  });

  it("signs the same person in and closes, without sending the failed write again", async () => {
    const { api, user, dialog } = await sessionEndsWhileWriting();
    api.mock({
      "POST /api/auth/login": () => aPerson({ workspaces: [], instance_role: "admin" }),
      "POST /api/workspaces": () => garden,
    });
    await user.type(dialog.getByLabelText("Password"), "correct horse{Enter}");

    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Sign in again" })).not.toBeInTheDocument(),
    );
    expect(api.calls("POST /api/auth/login")).toEqual([
      {
        path: null,
        query: {},
        body: { email: "ana@example.org", password: "correct horse", kind: "browser" },
      },
    ]);
    // Whether to try again is the person's decision: the form is as they left it.
    expect(api.calls("POST /api/workspaces")).toHaveLength(1);
    expect(screen.getByLabelText("Workspace name")).toHaveValue("Garden");

    await user.click(screen.getByRole("button", { name: "Create workspace" }));
    await waitFor(() => expect(api.calls("POST /api/workspaces")).toHaveLength(2));
  });

  it("starts the app again for another person, with nothing left of the first", async () => {
    const { api, user, dialog } = await sessionEndsWhileWriting();
    writeStored("last-workspace", "family");
    const bob = aPerson({ user_id: testId("UserId", 2), email: "bob@example.org" });
    api.mock({ "POST /api/auth/login": () => bob });

    await user.clear(dialog.getByLabelText("Email address"));
    await user.type(dialog.getByLabelText("Email address"), "bob@example.org");
    await user.type(dialog.getByLabelText("Password"), "correct horse");
    await user.click(dialog.getByRole("button", { name: "Sign in" }));

    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/"));
    expect(readStored("last-workspace")).toBeNull();
  });

  it("says that the password is wrong, in the dialog", async () => {
    const { api, user, dialog } = await sessionEndsWhileWriting();
    api.mock({ "POST /api/auth/login": () => apiFailure("invalid_credentials") });
    await user.type(dialog.getByLabelText("Password"), "wrong{Enter}");
    expect(await dialog.findByRole("alert")).toHaveTextContent(/do not match/);
  });

  it("can be closed, and leaves the page as it is", async () => {
    const { user, dialog } = await sessionEndsWhileWriting();
    await waitFor(() => expect(dialog.getByLabelText("Password")).toHaveFocus());
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Sign in again" })).not.toBeInTheDocument(),
    );
    expect(screen.getByLabelText("Workspace name")).toHaveValue("Garden");
  });

  it("closes when the person signs in in another tab", async () => {
    await sessionEndsWhileWriting();
    const otherTab = new BroadcastChannel("zettel");
    act(() => otherTab.postMessage({ person: aPerson().user_id }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Sign in again" })).not.toBeInTheDocument(),
    );
  });
});

describe("the dialog where passwords are for admins of the server", () => {
  const openFor = async (role: "admin" | "user") => {
    const user = userEvent.setup();
    const api = mockApi({
      ...emptySettings,
      "GET /api/auth/methods": () => ({
        password: "admins",
        new_accounts: "invited",
        providers: [{ key: "oidc", name: "authentik", sign_out_url: null }],
        redirect_to: null,
      }),
      "GET /api/session": () => signedIn({ instance_role: role }),
      "PATCH /api/me": () => apiFailure("unauthenticated"),
    });
    renderApp("/account/profile");
    const name = await screen.findByLabelText("Name");
    await user.type(name, " Smith{Enter}");
    const dialog = within(await screen.findByRole("dialog", { name: "Sign in again" }));
    await dialog.findByRole("button", { name: "Continue with authentik" });
    return { api, user, dialog, name };
  };

  it("takes an admin's password, and the page keeps what they have not saved", async () => {
    const { api, user, dialog, name } = await openFor("admin");
    api.mock({ "POST /api/auth/login": () => aPerson({ instance_role: "admin" }) });
    await user.type(dialog.getByLabelText("Password"), "correct horse{Enter}");
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Sign in again" })).not.toBeInTheDocument(),
    );
    expect(name).toHaveValue("Ana Smith");
  });

  it("says nothing of a password to anybody else", async () => {
    const { dialog } = await openFor("user");
    expect(dialog.queryByLabelText("Password")).not.toBeInTheDocument();
    expect(dialog.queryByText(/password/i)).not.toBeInTheDocument();
  });
});

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { daysFromNow } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { act, ana, ben, cy, dee, path, row, serve, url } from "./users-setup";

describe("changing an account", () => {
  it("disables one after saying what that does, and shows it once the server has", async () => {
    const user = userEvent.setup();
    const disabled = {
      ...ben,
      account: { status: "disabled", at: daysFromNow(0), by: "admin" },
    } as const;
    const { api, change } = serve({
      "PATCH /api/admin/users/{user_id}": () => {
        change([ana, disabled, cy, dee]);
        return disabled;
      },
    });
    renderApp(path);

    expect(within(await row("Ben")).queryByText("Disabled")).not.toBeInTheDocument();
    await act(user, "Ben", "Disable account…");
    const dialog = await screen.findByRole("alertdialog", { name: "Disable the account of Ben?" });
    expect(dialog).toHaveTextContent(
      "Signs Ben out everywhere and stops their API tokens. Their workspaces, roles and pages stay, and an admin of this server can enable the account again. Nobody else can, nor the sign-in provider. The public links that they keep end for good. If the account was broken into, also make a reset link before you enable it again. An intruder may have connected a sign-in of their own, and only a password reset removes that.",
    );
    expect(api.calls("PATCH /api/admin/users/{user_id}")).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Disable account" }));

    expect(await within(await row("Ben")).findByText("Disabled")).toBeInTheDocument();
    expect(api.calls("PATCH /api/admin/users/{user_id}")).toEqual([
      { path: { user_id: ben.id }, query: {}, body: { change: "disable" } },
    ]);
    // The answer shows the change, and the list is asked for again all the same.
    expect(api.calls("GET /api/admin/users")).toHaveLength(2);
  });

  it("shows in the row that a change is on its way, while its dialog waits", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    serve({
      "PATCH /api/admin/users/{user_id}": async () => {
        await answer.promise;
        return apiFailure("last_admin");
      },
    });
    renderApp(path);

    await act(user, "Cy", "Enable account…");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Enable account" }));
    // The list is behind the dialog, and says it there for when the dialog is left.
    const behind = await screen.findByRole("row", { name: /^Cy/, hidden: true });
    const busy = { name: "Saving the change to Cy", hidden: true };
    expect(await within(behind).findByRole("status", busy)).toBeInTheDocument();

    answer.resolve();
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "The account of Cy was not changed. This server needs at least one admin who can sign in. Make someone else an admin first.",
    );
    expect(within(behind).queryByRole("status", { hidden: true })).not.toBeInTheDocument();
  });

  // Disabling ended every session of the account. Enabling brings none back, and the old
  // password works again.
  it("says before enabling one that its owner has to sign in again, with the old password", async () => {
    const user = userEvent.setup();
    const enabled = { ...cy, account: { status: "enabled" } } as const;
    const { api, change } = serve({
      "PATCH /api/admin/users/{user_id}": () => {
        change([ana, ben, enabled, dee]);
        return enabled;
      },
    });
    renderApp(path);

    await act(user, "Cy", "Enable account…");
    const dialog = await screen.findByRole("alertdialog", { name: "Enable the account of Cy?" });
    expect(dialog).toHaveTextContent(
      "Cy was signed out everywhere when the account was disabled, and has to sign in again. The password they had works again at once, and so do their API tokens and the invites they made.",
    );
    expect(dialog).toHaveTextContent(
      "If they should choose a new password first, cancel this and make a reset link: it works while the account is disabled, too.",
    );
    expect(api.calls("PATCH /api/admin/users/{user_id}")).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Enable account" }));

    await waitFor(() =>
      expect(api.calls("PATCH /api/admin/users/{user_id}")).toEqual([
        { path: { user_id: cy.id }, query: {}, body: { change: "enable" } },
      ]),
    );
    const enabledRow = await row("Cy");
    await waitFor(() => expect(within(enabledRow).queryByText("Disabled")).not.toBeInTheDocument());
  });

  it("says before enabling one that the provider let go that this counts more than its word", async () => {
    const user = userEvent.setup();
    const at = daysFromNow(-1);
    const { change } = serve();
    change([
      ana,
      { ...cy, account: { status: "disabled", by: "provider", at } },
      { ...dee, account: { status: "disabled", by: "admin", at } },
    ]);
    renderApp(path);

    await act(user, "Cy", "Enable account…");
    const dialog = await screen.findByRole("alertdialog", { name: "Enable the account of Cy?" });
    expect(dialog).toHaveTextContent(
      /had let them go\. What you say counts .* before the provider has let them in once more, at a sign-in or/,
    );
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));

    await act(user, "Dee", "Enable account…");
    const other = await screen.findByRole("alertdialog", { name: "Enable the account of Dee?" });
    expect(other).not.toHaveTextContent(/sign-in provider/);
  });

  it("offers a reset link once an account is enabled, until something else is asked", async () => {
    const user = userEvent.setup();
    const enabled = { ...cy, account: { status: "enabled" } } as const;
    const { api, change } = serve({
      "PATCH /api/admin/users/{user_id}": () => {
        change([ana, ben, enabled, dee]);
        return enabled;
      },
      "POST /api/admin/users/{user_id}/reset-link": () => ({ url, expires_at: daysFromNow(1) }),
    });
    renderApp(path);

    await act(user, "Cy", "Enable account…");
    await user.click(await screen.findByRole("button", { name: "Enable account" }));

    const offer = await screen.findByRole("note");
    expect(offer).toHaveTextContent(
      "The account of Cy is enabled. They were signed out everywhere and have to sign in again. If they do not know their password any more, make them a reset link.",
    );
    await user.click(within(offer).getByRole("button", { name: "Make a reset link…" }));

    const dialog = await screen.findByRole("alertdialog", { name: "Make a reset link for Cy?" });
    // For an account that can sign in again, as it is now.
    expect(dialog).toHaveTextContent("The old password works until the link is used.");
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Make reset link" }));
    await screen.findByRole("dialog", { name: "Copy the reset link" });
    expect(api.calls("POST /api/admin/users/{user_id}/reset-link")).toEqual([
      { path: { user_id: cy.id }, query: {}, body: null },
    ]);
  });

  it("offers nothing after an account could not be enabled", async () => {
    const user = userEvent.setup();
    serve({ "PATCH /api/admin/users/{user_id}": () => apiFailure("unavailable") });
    renderApp(path);

    await act(user, "Cy", "Enable account…");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Enable account" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "We don't know if the account of Cy was changed.",
    );
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });

  it("says a refusal once, in the dialog that asked, and not above the list as well", async () => {
    const user = userEvent.setup();
    serve({ "PATCH /api/admin/users/{user_id}": () => apiFailure("last_admin") });
    renderApp(path);

    await act(user, "Ben", "Disable account…");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Disable account" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "The account of Ben was not changed. This server needs at least one admin who can sign in.",
    );
    expect(screen.getAllByText(/^The account of Ben was not changed\./)).toHaveLength(1);

    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(screen.queryByText(/^The account of Ben was not changed\./)).not.toBeInTheDocument();
  });

  it("says what a server admin can do before making one", async () => {
    const user = userEvent.setup();
    const { api } = serve({
      "PATCH /api/admin/users/{user_id}": () => ({ ...ben, instance_role: "admin" }),
    });
    renderApp(path);

    await act(user, "Ben", "Make server admin…");
    const dialog = await screen.findByRole("alertdialog", { name: "Make Ben a server admin?" });
    expect(dialog).toHaveTextContent("get into any account, and so into any workspace");
    await user.click(within(dialog).getByRole("button", { name: "Make admin" }));

    await waitFor(() =>
      expect(api.calls("PATCH /api/admin/users/{user_id}")[0]?.body).toEqual({
        change: "make_admin",
      }),
    );
  });

  it.each([
    [
      "last_admin",
      "This server needs at least one admin who can sign in. Make someone else an admin first.",
    ],
    ["conflict", "This cannot be done to the account you are signed in with. Ask another admin."],
  ] as const)("explains %s in the dialog, once", async (code, sentence) => {
    const user = userEvent.setup();
    serve({ "PATCH /api/admin/users/{user_id}": () => apiFailure(code) });
    renderApp(path);

    await act(user, "Dee", "Remove server admin…");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Take the server admin role from Dee?",
    });
    await user.click(within(dialog).getByRole("button", { name: "Remove admin role" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(sentence);
    expect(
      screen.queryByRole("heading", { name: `Mocked ${code}`, hidden: true }),
    ).not.toBeInTheDocument();
  });

  it("warns someone who gives up their own admin role, and then shows them out", async () => {
    const user = userEvent.setup();
    let role: "admin" | "user" = "admin";
    const api = mockApi({
      "GET /api/session": () => signedIn({ instance_role: role }),
      "GET /api/admin/users": () => listOf([ana, dee]),
      "PATCH /api/admin/users/{user_id}": () => {
        role = "user";
        return { ...ana, instance_role: "user" };
      },
    });
    renderApp(path);

    await act(user, "Ana", "Remove server admin…");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Give up your server admin role?",
    });
    expect(dialog).toHaveTextContent("You cannot undo this yourself");
    await user.click(within(dialog).getByRole("button", { name: "Remove admin role" }));

    expect(await screen.findByRole("heading", { name: "Not found" })).toBeInTheDocument();
    // The list is closed to them now. Asking for it again would only raise a refusal.
    expect(api.calls("GET /api/admin/users")).toHaveLength(1);
  });
});

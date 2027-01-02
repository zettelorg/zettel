import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { daysFromNow } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import {
  act,
  actionsFor,
  ana,
  ben,
  cy,
  dee,
  eli,
  path,
  row,
  secret,
  serve,
  url,
} from "./users-setup";

describe("the pages about the server", () => {
  it("are Users, Workspaces, Audit log, Single sign-on, Assistant and Search by meaning", async () => {
    serve();
    renderApp(path);
    const nav = await screen.findByRole("navigation", { name: "This server" });
    const links = within(nav).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual([
      "Users",
      "Workspaces",
      "Audit log",
      "Single sign-on",
      "Assistant",
      "Search by meaning",
    ]);
    expect(links[1]).toHaveAttribute("href", "/admin/workspaces");
    expect(links[2]).toHaveAttribute("href", "/admin/audit");
    expect(links[3]).toHaveAttribute("href", "/admin/sso");
    expect(links[4]).toHaveAttribute("href", "/admin/assistant");
  });
});

describe("the list of accounts", () => {
  it("shows each account with what sets it apart", async () => {
    serve();
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Accounts on this server" });
    expect(within(table).getAllByRole("row")).toHaveLength(5);

    const mine = await row("Ana");
    expect(within(mine).getByText("You")).toBeInTheDocument();
    expect(within(mine).getByText("Admin")).toBeInTheDocument();
    expect(within(await row("Ben")).queryByText("Admin")).not.toBeInTheDocument();
    expect(await row("Ben")).toHaveTextContent("3 days ago");
    expect(within(await row("Cy")).getByText("Disabled")).toBeInTheDocument();
    expect(await row("Cy")).toHaveTextContent("Never");
  });

  it("says when the sign-in provider disabled an account, which an admin can make last", async () => {
    const user = userEvent.setup();
    const { change } = serve();
    change([
      ana,
      { ...ben, account: { status: "disabled", at: daysFromNow(0), by: "provider" } },
      cy,
    ]);
    renderApp(path);
    expect(
      within(await row("Ben")).getByText("Disabled by the sign-in provider"),
    ).toBeInTheDocument();
    expect(within(await row("Cy")).getByText("Disabled")).toBeInTheDocument();
    const offered = await actionsFor(user, "Ben");
    expect(offered).toContain("Enable account…");
    expect(offered).toContain("Disable account…");
    const others = await actionsFor(user, "Cy");
    expect(others).toContain("Enable account…");
    expect(others).not.toContain("Disable account…");
  });

  it("offers each account what its state allows", async () => {
    const user = userEvent.setup();
    serve();
    renderApp(path);

    expect(await actionsFor(user, "Ben")).toEqual([
      "Make a reset link…",
      "Make server admin…",
      "Disable account…",
      "Delete account…",
    ]);
    await user.keyboard("{Escape}");
    // A reset link can be made for a disabled account as well.
    expect(await actionsFor(user, "Cy")).toEqual([
      "Make a reset link…",
      "Make server admin…",
      "Enable account…",
      "Delete account…",
    ]);
    await user.keyboard("{Escape}");
    expect(await actionsFor(user, "Dee")).toEqual([
      "Make a reset link…",
      "Remove server admin…",
      "Disable account…",
      "Delete account…",
    ]);
    await user.keyboard("{Escape}");
    // Nobody disables the account they are signed in with. They delete it in its own settings.
    expect(await actionsFor(user, "Ana")).toEqual(["Make a reset link…", "Remove server admin…"]);
  });

  it("shows who is an admin through the sign-in provider, and offers both ways out of it", async () => {
    const user = userEvent.setup();
    const { change } = serve();
    change([ana, eli]);
    renderApp(path);

    expect(within(await row("Eli")).getByText("Admin through single sign-on")).toBeInTheDocument();
    expect(await actionsFor(user, "Eli")).toEqual([
      "Make a reset link…",
      "Make server admin…",
      "Remove server admin…",
      "Disable account…",
      "Delete account…",
    ]);
    await user.click(screen.getByRole("menuitem", { name: "Remove server admin…" }));
    const taking = await screen.findByRole("alertdialog", {
      name: "Take the server admin role from Eli?",
    });
    expect(taking).toHaveTextContent(
      "Reset links they made for others stop working. Accounts and admins they made stay. If somebody else used the account, disable it and reset its password instead.",
    );
    expect(taking).toHaveTextContent(
      "Eli is an admin through a group at the sign-in provider, so this lasts only until they next sign in, or for a few minutes if this server asks the provider again. To end it for good, take them out of that group at the provider.",
    );
  });

  // The server refuses to make permanent what the viewer has through a group.
  it("does not offer the viewer to make their own admin role permanent", async () => {
    const user = userEvent.setup();
    const { change } = serve();
    change([{ ...ana, instance_role: "admin_by_provider" }, dee]);
    renderApp(path);
    expect(await actionsFor(user, "Ana")).toEqual(["Make a reset link…", "Remove server admin…"]);
  });
});

describe("a reset link", () => {
  it("says what it does, and shows the link once", async () => {
    const user = userEvent.setup();
    const { api } = serve({
      "POST /api/admin/users/{user_id}/reset-link": () => ({ url, expires_at: daysFromNow(1) }),
    });
    const { queryClient } = renderApp(path);

    await act(user, "Ben", "Make a reset link…");
    const dialog = await screen.findByRole("alertdialog", { name: "Make a reset link for Ben?" });
    expect(dialog).toHaveTextContent("Whoever opens the link can choose a new password");
    expect(dialog).toHaveTextContent(
      "The old password works until the link is used. If the account was broken into, disable it first.",
    );
    expect(dialog).toHaveTextContent(
      "Using the link signs Ben out everywhere, deletes their API tokens, cancels the invites they made that are still open, and disconnects single sign-on.",
    );
    expect(api.calls("POST /api/admin/users/{user_id}/reset-link")).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Make reset link" }));

    const shown = await screen.findByRole("dialog", { name: "Copy the reset link" });
    expect(within(shown).getByLabelText("Reset link")).toHaveValue(url);
    expect(shown).toHaveTextContent("This link is shown only this once.");
    expect(api.calls("POST /api/admin/users/{user_id}/reset-link")).toEqual([
      { path: { user_id: ben.id }, query: {}, body: null },
    ]);

    const kept = JSON.stringify([
      queryClient
        .getQueryCache()
        .getAll()
        .map(({ state }) => state.data),
      queryClient
        .getMutationCache()
        .getAll()
        .map(({ state }) => [state.data, state.variables]),
      Object.entries(window.localStorage),
      Object.entries(window.sessionStorage),
    ]);
    expect(kept).not.toContain(secret);

    await user.click(within(shown).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.body.innerHTML).not.toContain(secret);
  });

  it("says for a disabled account that the link does not enable it", async () => {
    const user = userEvent.setup();
    serve();
    renderApp(path);

    await act(user, "Cy", "Make a reset link…");
    const dialog = await screen.findByRole("alertdialog", { name: "Make a reset link for Cy?" });
    expect(dialog).toHaveTextContent(
      "The account stays disabled when the link is used. Enable it only afterwards: as soon as it is enabled, the old password works again.",
    );
    expect(dialog).not.toHaveTextContent("The old password works until the link is used.");
  });
});

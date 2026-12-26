import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AdminUser } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { daysFromNow, testId, testTime } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

const path = "/admin/users";
const secret = "ef".repeat(32);
const url = `https://notes.example.org/reset#${secret}`;

function aUser(n: number, changes: Partial<AdminUser> = {}): AdminUser {
  return {
    id: testId("UserId", n),
    email: "ana@example.org",
    display_name: "Ana",
    instance_role: "admin",
    account: { status: "enabled" },
    created_at: testTime("2026-01-05T08:00:00Z"),
    last_seen_at: daysFromNow(0),
    ...changes,
  };
}

const ana = aUser(1);
const ben = aUser(2, {
  display_name: "Ben",
  email: "ben@example.org",
  instance_role: "user",
  last_seen_at: daysFromNow(-3),
});
const cy = aUser(3, {
  display_name: "Cy",
  email: "cy@example.org",
  instance_role: "user",
  account: { status: "disabled", at: daysFromNow(-1) },
  last_seen_at: null,
});
const dee = aUser(4, { display_name: "Dee", email: "dee@example.org" });
const eli = aUser(5, {
  display_name: "Eli",
  email: "eli@example.org",
  instance_role: "admin_by_provider",
});

function serve(more: MockHandlers = {}) {
  let users = [ana, ben, cy, dee];
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/users": () => users,
    ...more,
  });
  return {
    api,
    change: (next: AdminUser[]) => {
      users = next;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

async function actionsFor(user: UserEvent, name: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  return (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
}

async function act(user: UserEvent, name: string, action: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  await user.click(await screen.findByRole("menuitem", { name: action }));
}

describe("the pages about the server", () => {
  it("are Users, Audit log and Single sign-on", async () => {
    serve();
    renderApp(path);
    const nav = await screen.findByRole("navigation", { name: "This server" });
    const links = within(nav).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(["Users", "Audit log", "Single sign-on"]);
    expect(links[1]).toHaveAttribute("href", "/admin/audit");
    expect(links[2]).toHaveAttribute("href", "/admin/sso");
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

  it("offers each account what its state allows", async () => {
    const user = userEvent.setup();
    serve();
    renderApp(path);

    expect(await actionsFor(user, "Ben")).toEqual([
      "Make a reset link…",
      "Make server admin…",
      "Disable account…",
    ]);
    await user.keyboard("{Escape}");
    // A reset link can be made for a disabled account as well.
    expect(await actionsFor(user, "Cy")).toEqual([
      "Make a reset link…",
      "Make server admin…",
      "Enable account",
    ]);
    await user.keyboard("{Escape}");
    expect(await actionsFor(user, "Dee")).toEqual([
      "Make a reset link…",
      "Remove server admin…",
      "Disable account…",
    ]);
    await user.keyboard("{Escape}");
    // Nobody disables the account they are signed in with.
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
    ]);
    await user.click(screen.getByRole("menuitem", { name: "Remove server admin…" }));
    const taking = await screen.findByRole("alertdialog", {
      name: "Take the server admin role from Eli?",
    });
    expect(taking).toHaveTextContent(
      "Reset links they made for others stop working. Accounts and admins they made stay. If somebody else used the account, disable it and reset its password instead.",
    );
    expect(taking).toHaveTextContent(
      "Eli is an admin through a group at the sign-in provider, so this lasts only until they next sign in. To end it for good, take them out of that group at the provider.",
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

describe("changing an account", () => {
  it("disables one after saying what that does, and shows it once the server has", async () => {
    const user = userEvent.setup();
    const disabled = { ...ben, account: { status: "disabled", at: daysFromNow(0) } } as const;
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
      "Signs Ben out everywhere and stops their API tokens. Their workspaces, roles and pages stay, and you can enable the account again. If the account was broken into, also make a reset link before you enable it again. An intruder may have connected a sign-in of their own, and only a password reset removes that.",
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

  it("shows each account's change on its way, and each refusal, when two overlap", async () => {
    const user = userEvent.setup();
    const answers = { cy: deferred(), ben: deferred() };
    serve({
      "PATCH /api/admin/users/{user_id}": async ({ path: { user_id } }) => {
        await (user_id === cy.id ? answers.cy : answers.ben).promise;
        return apiFailure("last_admin");
      },
    });
    renderApp(path);

    await act(user, "Cy", "Enable account");
    const busy = { name: "Saving the change to Cy" };
    expect(await within(await row("Cy")).findByRole("status", busy)).toBeInTheDocument();
    // The button of the menu keeps its place and its focus while it waits.
    expect(within(await row("Cy")).getByRole("button", { name: "Actions for Cy" })).toBeEnabled();

    answers.cy.resolve();
    expect(await screen.findByText(/^The account of Cy was not changed\./)).toHaveTextContent(
      "This server needs at least one admin who can sign in. Make someone else an admin first.",
    );
    expect(within(await row("Cy")).queryByRole("status")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "Mocked last_admin", hidden: true }),
    ).not.toBeInTheDocument();
  });

  it("enables one at once: nothing is lost by it", async () => {
    const user = userEvent.setup();
    const enabled = { ...cy, account: { status: "enabled" } } as const;
    const { api, change } = serve({
      "PATCH /api/admin/users/{user_id}": () => {
        change([ana, ben, enabled, dee]);
        return enabled;
      },
    });
    renderApp(path);

    await act(user, "Cy", "Enable account");

    await waitFor(() =>
      expect(api.calls("PATCH /api/admin/users/{user_id}")).toEqual([
        { path: { user_id: cy.id }, query: {}, body: { change: "enable" } },
      ]),
    );
    const enabledRow = await row("Cy");
    await waitFor(() => expect(within(enabledRow).queryByText("Disabled")).not.toBeInTheDocument());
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
      "GET /api/admin/users": () => [ana, dee],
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

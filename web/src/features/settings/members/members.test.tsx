import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Member, UserId, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

import { aMember, anaAs, family, findToast, queryToast } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/members";
const workspace_id = testId("WorkspaceId", 1);
const ana = testId("UserId", 1);
const ben = testId("UserId", 2);

function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let members: readonly Member[] = family.map((member) =>
    member.user_id === ana ? { ...member, role } : member,
  );
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    "GET /api/auth/methods": passwordOnly,
    [`GET ${W}/members`]: () => [...members],
    ...more,
  });
  return {
    api,
    change: (next: readonly Member[]) => {
      members = next;
    },
    /** The list as the server would have it after giving `user` this role. */
    give: (user: UserId, to: WorkspaceRole) => {
      members = members.map((member) =>
        member.user_id === user ? { ...member, role: to } : member,
      );
      const changed = members.find((member) => member.user_id === user);
      if (changed === undefined) throw new Error("no such member");
      return changed;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });
const roleOf = async (name: string) =>
  within(await row(name)).getByRole("combobox", { name: `Role of ${name}` });

async function pick(user: UserEvent, name: string, option: string) {
  await user.click(await roleOf(name));
  await user.click(await screen.findByRole("option", { name: option }));
}

async function optionsFor(user: UserEvent, name: string) {
  await user.click(await roleOf(name));
  const options = within(await screen.findByRole("listbox")).getAllByRole("option");
  await user.keyboard("{Escape}");
  return options.map((option) => option.textContent);
}

async function askToRemove(user: UserEvent, name: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  await user.click(await screen.findByRole("menuitem", { name: "Remove from workspace…" }));
  return screen.findByRole("alertdialog", { name: `Remove ${name} from Family?` });
}

describe("the list of members", () => {
  it("shows everyone with their address and role, and marks the viewer", async () => {
    serve("member");
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Members of Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(5);
    expect(within(await row("Ana")).getByText("You")).toBeInTheDocument();
    expect(within(await row("Ben")).getByText("ben@example.org")).toBeInTheDocument();
    expect(within(await row("Ben")).getByText("Admin")).toBeInTheDocument();
    expect(within(await row("Gus")).getByText("Guest")).toBeInTheDocument();
  });

  it("is read-only for a member, and asks nothing about sign-in providers", async () => {
    const { api } = serve("member");
    renderApp(path);
    await row("Ben");
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Invite people" })).not.toBeInTheDocument();
    expect(api.calls("GET /api/auth/methods")).toEqual([]);
  });

  it("becomes 'not found' when the workspace is gone", async () => {
    serve("member", { [`GET ${W}/members`]: () => apiFailure("not_found") });
    renderApp(path);
    expect(await screen.findByRole("heading", { name: "Not found" })).toBeInTheDocument();
  });

  it("leads an admin to the invites", async () => {
    serve("admin");
    renderApp(path);
    expect(await screen.findByRole("link", { name: "Invite people" })).toHaveAttribute(
      "href",
      "/w/family/settings/invites",
    );
  });
});

describe("the roles on offer", () => {
  it("are all four for an owner, for anyone", async () => {
    const user = userEvent.setup();
    serve("owner");
    renderApp(path);
    expect(await optionsFor(user, "Ben")).toEqual(["Guest", "Member", "Admin", "Owner"]);
    expect(await optionsFor(user, "Gus")).toEqual(["Guest", "Member", "Admin", "Owner"]);
  });

  it("stop below owner for an admin, who cannot touch an owner at all", async () => {
    const user = userEvent.setup();
    const { change } = serve("admin");
    change([...family]);
    renderApp(path);
    expect(await optionsFor(user, "Cy")).toEqual(["Guest", "Member", "Admin"]);
    const owner = await row("Ana");
    expect(within(owner).queryByRole("combobox")).not.toBeInTheDocument();
    expect(within(owner).getByText("Owner")).toBeInTheDocument();
    expect(within(owner).queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();
  });
});

describe("a workspace whose owners cannot sign in", () => {
  const locked = family.map((member): Member =>
    member.role === "owner" ? { ...member, account: "disabled" } : member,
  );

  it("lets an admin make someone an owner, and says why", async () => {
    const user = userEvent.setup();
    const { api, change, give } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    change([
      aMember({ role: "admin" }),
      ...locked.slice(1),
      aMember({
        user_id: testId("UserId", 9),
        display_name: "Olga",
        email: "olga@example.org",
        account: "disabled",
      }),
    ]);
    renderApp(path);

    expect(await screen.findByRole("note")).toHaveTextContent(
      "No owner of Family can sign in: their accounts are disabled. Until one can, you may make someone else an owner",
    );
    expect(within(await row("Olga")).getByText("Account disabled")).toBeInTheDocument();
    expect(within(await row("Olga")).queryByRole("combobox")).not.toBeInTheDocument();
    expect(await optionsFor(user, "Cy")).toEqual(["Guest", "Member", "Admin", "Owner"]);

    await pick(user, "Cy", "Owner");
    await waitFor(() =>
      expect(api.calls(`PATCH ${W}/members/{user_id}`)[0]?.body).toEqual({ role: "owner" }),
    );
    // With an owner who can sign in, the exception is over.
    await waitFor(() => expect(screen.queryByRole("note")).not.toBeInTheDocument());
    expect(within(await row("Ben")).getByRole("combobox")).toBeInTheDocument();
    expect(within(await row("Cy")).queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("does not offer it while one owner can", async () => {
    const user = userEvent.setup();
    const { change } = serve("admin");
    change([
      aMember({ role: "admin" }),
      ...family.slice(1),
      aMember({
        user_id: testId("UserId", 9),
        display_name: "Olga",
        email: "olga@example.org",
      }),
    ]);
    renderApp(path);
    expect(await optionsFor(user, "Cy")).toEqual(["Guest", "Member", "Admin"]);
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });
});

describe("changing a role", () => {
  it("sends exactly the role, shows it once the server has answered, and reloads the list", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id }, body }) => {
        await answer.promise;
        return give(user_id, body.role);
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    const select = await roleOf("Cy");
    // Not shown as done before it is.
    expect(await within(await row("Cy")).findByRole("status")).toHaveAccessibleName(
      "Changing the role of Cy",
    );
    expect(select).toHaveTextContent("Member");

    answer.resolve();
    await waitFor(() => expect(select).toHaveTextContent("Admin"));
    await waitFor(() =>
      expect(within(select.closest("tr") ?? select).queryByRole("status")).toBeNull(),
    );
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: testId("UserId", 3) }, query: {}, body: { role: "admin" } },
    ]);
    await waitFor(() => expect(api.calls(`GET ${W}/members`)).toHaveLength(2));
  });

  it("leaves the focus on the role while it waits and afterwards", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const { give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id }, body }) => {
        await answer.promise;
        return give(user_id, body.role);
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    const select = await roleOf("Cy");
    await within(await row("Cy")).findByRole("status");
    expect(select).toHaveFocus();
    expect(select).toBeEnabled();

    answer.resolve();
    await waitFor(() => expect(select).toHaveTextContent("Admin"));
    expect(select).toHaveFocus();
  });

  it("shows each person's change on its way, and each refusal, when two overlap", async () => {
    const user = userEvent.setup();
    const answers = { cy: deferred(), gus: deferred() };
    serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id } }) => {
        await (user_id === testId("UserId", 3) ? answers.cy : answers.gus).promise;
        return apiFailure(user_id === testId("UserId", 3) ? "forbidden" : "not_found");
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    await pick(user, "Gus", "Member");
    expect(within(await row("Cy")).getByRole("status")).toBeInTheDocument();
    expect(within(await row("Gus")).getByRole("status")).toBeInTheDocument();

    answers.cy.resolve();
    expect(await screen.findByText(/^Cy's role was not changed\./)).toHaveTextContent(
      "Only an owner can make someone an owner, or change an owner's role.",
    );
    // Gus's is still on its way, and Cy's refusal stays when Gus's arrives.
    expect(within(await row("Gus")).getByRole("status")).toBeInTheDocument();
    answers.gus.resolve();
    expect(await screen.findByText(/^Gus's role was not changed\./)).toHaveTextContent(
      "Gus is no longer a member: someone has removed them in the meantime.",
    );
    expect(screen.getByText(/^Cy's role was not changed\./)).toBeInTheDocument();
    expect(queryToast("Mocked forbidden")).not.toBeInTheDocument();
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
  });

  it("explains last_owner with what to do, and reloads the list that was out of date", async () => {
    const user = userEvent.setup();
    const { api } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: () => apiFailure("last_owner"),
    });
    renderApp(path);

    await pick(user, "Cy", "Guest");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Cy's role was not changed. Family needs at least one owner. Make someone else an owner first.",
    );
    expect(await roleOf("Cy")).toHaveTextContent("Member");
    expect(queryToast("Mocked last_owner")).not.toBeInTheDocument();
    await waitFor(() => expect(api.calls(`GET ${W}/members`)).toHaveLength(2));
  });

  it("asks who the viewer is now when the server says they may not", async () => {
    const user = userEvent.setup();
    const { api } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: () => apiFailure("forbidden"),
    });
    renderApp(path);
    await pick(user, "Cy", "Guest");
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(1));
  });

  it("asks before lowering an admin, whose open invites end with the role", async () => {
    const user = userEvent.setup();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    renderApp(path);

    await pick(user, "Ben", "Member");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Lower the role of Ben to Member?",
    });
    expect(dialog).toHaveTextContent(
      "The invites they made that are still open stop working at once.",
    );
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Lower role" }));
    await waitFor(() =>
      expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([
        { path: { workspace_id, user_id: ben }, query: {}, body: { role: "member" } },
      ]),
    );
  });

  it("does not ask before a change that the same click could undo", async () => {
    const user = userEvent.setup();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    renderApp(path);
    // Up, and down without leaving the admins or without having been one.
    await pick(user, "Cy", "Admin");
    await pick(user, "Gus", "Member");
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(2));
    await pick(user, "Gus", "Guest");
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(3));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("asks before the viewer lowers their own role, and then reads the session", async () => {
    const user = userEvent.setup();
    const { api, give } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    renderApp(path);

    await pick(user, "Ana", "Member");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Lower your own role to Member?",
    });
    expect(dialog).toHaveTextContent("You cannot undo this yourself");
    expect(dialog).toHaveTextContent("The invites you made that are still open stop working.");
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Lower my role" }));
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(1));
    // What the viewer may do now comes with the session.
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(1));
  });

  it("does not ask for a list that someone who made themselves a guest may not see", async () => {
    const user = userEvent.setup();
    let role: WorkspaceRole = "admin";
    const api = mockApi({
      "GET /api/session": () => anaAs(role),
      "GET /api/auth/methods": passwordOnly,
      // The server refuses a guest. A toast would say so if the page asked.
      [`GET ${W}/members`]: () =>
        role === "guest" ? apiFailure("forbidden") : [aMember({ role }), ...family.slice(1)],
      [`PATCH ${W}/members/{user_id}`]: () => {
        role = "guest";
        return aMember({ role });
      },
    });
    renderApp(path);

    await pick(user, "Ana", "Guest");
    await user.click(await screen.findByRole("button", { name: "Lower my role" }));

    expect(await screen.findByRole("note")).toHaveTextContent(/Guests of Family cannot see/);
    expect(api.calls(`GET ${W}/members`)).toHaveLength(1);
    expect(queryToast("Mocked forbidden")).not.toBeInTheDocument();
  });
});

describe("removing someone", () => {
  it("asks first, says what is lost, waits for the server and reloads the list", async () => {
    const user = userEvent.setup();
    const { api, change } = serve("admin", {
      [`DELETE ${W}/members/{user_id}`]: () => {
        change(family.filter((member) => member.user_id !== ben));
        return null;
      },
    });
    renderApp(path);

    const dialog = await askToRemove(user, "Ben");
    expect(dialog).toHaveTextContent(
      "They lose access to every page in Family at once, and invite links they made stop working.",
    );
    expect(dialog).not.toHaveTextContent("group");
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Ben/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: ben }, query: {}, body: null },
    ]);
  });

  it("gives the focus to the page's heading when the row that had it is gone", async () => {
    const user = userEvent.setup();
    const { change } = serve("admin", {
      [`DELETE ${W}/members/{user_id}`]: () => {
        change(family.filter((member) => member.user_id !== ben));
        return null;
      },
    });
    renderApp(path);

    const dialog = await askToRemove(user, "Ben");
    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("heading", { name: "Members" })).toHaveFocus());
  });

  it("says that a group at the sign-in provider may bring them back, when there is one", async () => {
    const user = userEvent.setup();
    serve("admin", {
      "GET /api/auth/methods": () => ({
        ...passwordOnly(),
        providers: [{ key: "oidc", name: "authentik", sign_out_url: null }],
      }),
    });
    renderApp(path);

    expect(await askToRemove(user, "Ben")).toHaveTextContent(
      "If a group at authentik adds them here, take them out of that group first, or they are back at their next sign-in.",
    );
  });

  it("says nothing about a provider when the server cannot say whether there is one", async () => {
    const user = userEvent.setup();
    serve("admin", { "GET /api/auth/methods": () => apiFailure("unavailable") });
    renderApp(path);
    expect(await askToRemove(user, "Ben")).not.toHaveTextContent("group");
  });

  it("is not offered for the viewer, who leaves on the General page", async () => {
    serve("owner");
    renderApp(path);
    await row("Ben");
    expect(screen.queryByRole("button", { name: "Actions for Ana" })).not.toBeInTheDocument();
  });

  it.each([
    ["last_owner", "Ben is the only owner of Family. Make someone else an owner first."],
    ["not_found", "Ben is no longer a member: someone has removed them in the meantime."],
  ] as const)(
    "explains %s in the dialog, which stays, and reloads the list",
    async (code, text) => {
      const user = userEvent.setup();
      const { api } = serve("owner", { [`DELETE ${W}/members/{user_id}`]: () => apiFailure(code) });
      renderApp(path);

      const dialog = await askToRemove(user, "Ben");
      await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

      expect(await within(dialog).findByRole("alert")).toHaveTextContent(text);
      expect(queryToast(`Mocked ${code}`)).not.toBeInTheDocument();
      expect(api.calls(`GET ${W}/members`)).toHaveLength(2);
    },
  );

  it("leaves what it does not explain to a toast, and says that it did not work", async () => {
    const user = userEvent.setup();
    serve("owner", { [`DELETE ${W}/members/{user_id}`]: () => apiFailure("unavailable") });
    renderApp(path);

    const dialog = await askToRemove(user, "Ben");
    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("That did not work.");
    expect(await findToast("Something went wrong on the server. Try again.")).toBeInTheDocument();
  });
});

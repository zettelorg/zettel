import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Member, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { aMember, anaAs, family, queryToast } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/members";
const workspace_id = testId("WorkspaceId", 1);
const ben = testId("UserId", 2);

function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let members: readonly Member[] = family.map((member) =>
    member.user_id === testId("UserId", 1) ? { ...member, role } : member,
  );
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [`GET ${W}/members`]: () => [...members],
    ...more,
  });
  return {
    api,
    change: (next: readonly Member[]) => {
      members = next;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

async function pick(user: UserEvent, name: string, option: string) {
  await user.click(within(await row(name)).getByRole("combobox", { name: `Role of ${name}` }));
  await user.click(await screen.findByRole("option", { name: option }));
}

async function optionsFor(user: UserEvent, name: string) {
  await user.click(within(await row(name)).getByRole("combobox", { name: `Role of ${name}` }));
  const options = within(await screen.findByRole("listbox")).getAllByRole("option");
  await user.keyboard("{Escape}");
  return options.map((option) => option.textContent);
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

  it("is read-only for a member", async () => {
    serve("member");
    renderApp(path);
    await row("Ben");
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Invite people" })).not.toBeInTheDocument();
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

describe("changing a role", () => {
  it("sends exactly the role, shows it once the server has answered, and reloads the list", async () => {
    const user = userEvent.setup();
    let answer: (() => void) | undefined;
    const { api, change } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ body }) => {
        await new Promise<void>((resolve) => {
          answer = resolve;
        });
        const [, old] = family;
        if (old === undefined) throw new Error("no Ben");
        const changed = { ...old, role: body.role };
        change(family.map((member) => (member.user_id === ben ? changed : member)));
        return changed;
      },
    });
    renderApp(path);

    await pick(user, "Ben", "Member");
    const select = within(await row("Ben")).getByRole("combobox", { name: "Role of Ben" });
    // Not shown as done before it is.
    await waitFor(() => expect(select).toBeDisabled());
    expect(select).toHaveTextContent("Admin");

    answer?.();
    await waitFor(() => expect(select).toHaveTextContent("Member"));
    expect(select).toBeEnabled();
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: ben }, query: {}, body: { role: "member" } },
    ]);
    await waitFor(() => expect(api.calls(`GET ${W}/members`)).toHaveLength(2));
  });

  it.each([
    ["last_owner", "Family needs at least one owner. Make someone else an owner first."],
    ["forbidden", "Only an owner can make someone an owner, or change an owner's role."],
  ] as const)("explains %s with what to do, once", async (code, sentence) => {
    const user = userEvent.setup();
    serve("owner", { [`PATCH ${W}/members/{user_id}`]: () => apiFailure(code) });
    renderApp(path);

    await pick(user, "Ben", "Guest");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      `Ben's role was not changed. ${sentence}`,
    );
    expect(within(await row("Ben")).getByRole("combobox")).toHaveTextContent("Admin");
    expect(queryToast(`Mocked ${code}`)).not.toBeInTheDocument();
  });

  it("asks before the viewer lowers their own role", async () => {
    const user = userEvent.setup();
    const { api } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: ({ body }) => aMember({ role: body.role }),
    });
    renderApp(path);

    await pick(user, "Ana", "Member");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Lower your own role to Member?",
    });
    expect(dialog).toHaveTextContent("You cannot undo this yourself");
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Lower my role" }));
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(1));
    // What the viewer may do now comes with the session.
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(1));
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

    await user.click(within(await row("Ben")).getByRole("button", { name: "Actions for Ben" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove from workspace…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Remove Ben from Family?" });
    expect(dialog).toHaveTextContent(
      "They lose access to every page in Family at once, and invite links they made stop working.",
    );
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Ben/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: ben }, query: {}, body: null },
    ]);
  });

  it("is not offered for the viewer, who leaves on the General page", async () => {
    serve("owner");
    renderApp(path);
    await row("Ben");
    expect(screen.queryByRole("button", { name: "Actions for Ana" })).not.toBeInTheDocument();
  });

  it("explains a refusal in the dialog, which stays", async () => {
    const user = userEvent.setup();
    serve("owner", { [`DELETE ${W}/members/{user_id}`]: () => apiFailure("last_owner") });
    renderApp(path);

    await user.click(within(await row("Ben")).getByRole("button", { name: "Actions for Ben" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove from workspace…" }));
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben is the only owner of Family. Make someone else an owner first.",
    );
    expect(queryToast("Mocked last_owner")).not.toBeInTheDocument();
  });
});

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Group, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { aGroup, anaAs, family, findToast, queryToast } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/groups";
const workspace_id = testId("WorkspaceId", 1);
const design = testId("GroupId", 1);
const ana = testId("UserId", 1);
const cy = testId("UserId", 3);

function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let groups: Group[] = [
    aGroup({ member_ids: [ana, cy] }),
    aGroup({ id: testId("GroupId", 2), name: "Writers" }),
  ];
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [`GET ${W}/groups`]: () => groups,
    [`GET ${W}/members`]: () => [...family],
    ...more,
  });
  return {
    api,
    change: (next: Group[]) => {
      groups = next;
    },
    groups: () => groups,
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

describe("the list of groups", () => {
  it("shows each group with how many people are in it", async () => {
    serve("member");
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Groups of Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(3);
    expect(within(await row("Design")).getByText("2 members")).toBeInTheDocument();
    expect(within(await row("Writers")).getByText("Nobody yet")).toBeInTheDocument();
  });

  it("is read-only for a member, who can still see who is in a group", async () => {
    const user = userEvent.setup();
    serve("member");
    renderApp(path);
    await row("Design");
    expect(screen.queryByRole("button", { name: "New group" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Members of Design" }));
    const dialog = await screen.findByRole("dialog", { name: "Members of Design" });
    expect(within(dialog).getByText("Ana")).toBeInTheDocument();
    expect(within(dialog).getByText("Cy")).toBeInTheDocument();
    expect(within(dialog).queryByText("Ben")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
  });

  it("says what groups are for when there is none, and offers an admin the first", async () => {
    const { change } = serve("admin");
    change([]);
    renderApp(path);
    expect(await screen.findByText("No groups yet")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New group" })).toBeInTheDocument();
  });
});

describe("making and changing a group", () => {
  it("creates one with exactly the name that was typed, and reloads the list", async () => {
    const user = userEvent.setup();
    const { api, change, groups } = serve("admin", {
      [`POST ${W}/groups`]: ({ body }) => {
        const made = aGroup({ id: testId("GroupId", 3), name: body.name });
        change([...groups(), made]);
        return made;
      },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New group" }));
    const dialog = await screen.findByRole("dialog", { name: "New group" });
    const create = within(dialog).getByRole("button", { name: "Create group" });
    expect(create).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Name"), "Reviewers");
    await user.click(create);

    expect(await row("Reviewers")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(api.calls(`POST ${W}/groups`)).toEqual([
      { path: { workspace_id }, query: {}, body: { name: "Reviewers" } },
    ]);
  });

  it("says next to the field that the name is taken, and keeps the dialog", async () => {
    const user = userEvent.setup();
    serve("admin", { [`POST ${W}/groups`]: () => apiFailure("conflict") });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New group" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Design{Enter}");

    expect(
      await within(dialog).findByText("A group called Design exists already. Choose another name."),
    ).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Name")).toBeInvalid();
    expect(queryToast("Mocked conflict")).not.toBeInTheDocument();
  });

  it("renames one", async () => {
    const user = userEvent.setup();
    const { api, change, groups } = serve("admin", {
      [`PATCH ${W}/groups/{group_id}`]: ({ body }) => {
        const renamed = aGroup({ name: body.name, member_ids: [ana, cy] });
        change(groups().map((group) => (group.id === design ? renamed : group)));
        return renamed;
      },
    });
    renderApp(path);

    await user.click(
      within(await row("Design")).getByRole("button", { name: "Actions for Design" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const dialog = await screen.findByRole("dialog", { name: "Rename Design" });
    const field = within(dialog).getByLabelText("Name");
    expect(field).toHaveValue("Design");
    await user.clear(field);
    await user.type(field, "Studio");
    await user.click(within(dialog).getByRole("button", { name: "Save name" }));

    expect(await row("Studio")).toBeInTheDocument();
    expect(api.calls(`PATCH ${W}/groups/{group_id}`)).toEqual([
      { path: { workspace_id, group_id: design }, query: {}, body: { name: "Studio" } },
    ]);
  });

  it("deletes one after asking, and says what its members lose", async () => {
    const user = userEvent.setup();
    const { api, change, groups } = serve("admin", {
      [`DELETE ${W}/groups/{group_id}`]: () => {
        change(groups().filter((group) => group.id !== design));
        return null;
      },
    });
    renderApp(path);

    await user.click(
      within(await row("Design")).getByRole("button", { name: "Actions for Design" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Delete the group Design?" });
    expect(dialog).toHaveTextContent(
      "Its 2 members lose access to every page that is shared with them only through Design. This cannot be undone.",
    );
    await user.click(within(dialog).getByRole("button", { name: "Delete group" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Design/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/groups/{group_id}`)).toEqual([
      { path: { workspace_id, group_id: design }, query: {}, body: null },
    ]);
  });
});

describe("who is in a group", () => {
  async function openMembers(role: WorkspaceRole, more: MockHandlers = {}) {
    const user = userEvent.setup();
    const served = serve(role, more);
    renderApp(path);
    await user.click(await screen.findByRole("button", { name: "Members of Design" }));
    const dialog = await screen.findByRole("dialog", { name: "Members of Design" });
    return { user, dialog, ...served };
  }

  it("lists everyone in the workspace, with those in the group checked", async () => {
    const { dialog } = await openMembers("admin");
    expect(within(dialog).getAllByRole("checkbox")).toHaveLength(4);
    expect(within(dialog).getByRole("checkbox", { name: "Ana" })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).not.toBeChecked();
    expect(dialog).toHaveTextContent("Whoever is in the group can open the pages shared with it.");
  });

  it("narrows the list by name or address while typing", async () => {
    const { user, dialog } = await openMembers("admin");
    await user.type(within(dialog).getByLabelText("Filter people"), "GUS@");
    expect(within(dialog).getAllByRole("checkbox")).toHaveLength(1);
    expect(within(dialog).getByRole("checkbox", { name: "Gus" })).toBeInTheDocument();

    await user.clear(within(dialog).getByLabelText("Filter people"));
    await user.type(within(dialog).getByLabelText("Filter people"), "nobody");
    expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
    expect(within(dialog).getByText("Nobody in Family matches “nobody”.")).toBeInTheDocument();
  });

  it("adds and removes at once, with one request each", async () => {
    const { user, dialog, api } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => new Promise(() => undefined),
      [`DELETE ${W}/groups/{group_id}/members/{user_id}`]: () => new Promise(() => undefined),
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    // Shown before the server has answered.
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).toBeChecked();
    await user.click(within(dialog).getByRole("checkbox", { name: "Cy" }));
    expect(within(dialog).getByRole("checkbox", { name: "Cy" })).not.toBeChecked();

    const input = { workspace_id, group_id: design };
    expect(api.calls(`PUT ${W}/groups/{group_id}/members/{user_id}`)).toEqual([
      { path: { ...input, user_id: testId("UserId", 2) }, query: {}, body: null },
    ]);
    expect(api.calls(`DELETE ${W}/groups/{group_id}/members/{user_id}`)).toEqual([
      { path: { ...input, user_id: cy }, query: {}, body: null },
    ]);
  });

  it("takes a change back, and says so, when the server refuses", async () => {
    const { user, dialog } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => apiFailure("forbidden"),
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben was not added to Design.",
    );
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).not.toBeChecked();
    // Why, in the server's words.
    expect(await findToast("Mocked forbidden")).toBeInTheDocument();
  });

  it("reloads the groups once the server has taken a change", async () => {
    const { user, dialog, api, change } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => {
        change([aGroup({ member_ids: [ana, cy, testId("UserId", 2)] })]);
        return null;
      },
    });
    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    await waitFor(() => expect(api.calls(`GET ${W}/groups`)).toHaveLength(2));
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).toBeChecked();
    // Behind the dialog, where the list has changed as well.
    expect(await screen.findByText("3 members")).toBeInTheDocument();
  });
});

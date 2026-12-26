import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Group, WorkspaceRole } from "@/api/types";
import { keys } from "@/api/keys";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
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
    serve("admin", { [`POST ${W}/groups`]: () => apiFailure("conflict", { field: "name" }) });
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

  // The same code, but about no field: the workspace is full, and another name would not help.
  it("says that the workspace has all the groups it can have, and what to do", async () => {
    const user = userEvent.setup();
    serve("admin", { [`POST ${W}/groups`]: () => apiFailure("conflict") });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New group" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "One more{Enter}");

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "A workspace has at most 200 groups. Delete one that is no longer needed, then make this one.",
    );
    expect(within(dialog).getByLabelText("Name")).toBeValid();
    expect(queryToast("Mocked conflict")).not.toBeInTheDocument();
  });

  it("says that a group it was about to rename is gone, and shows the list as it is", async () => {
    const user = userEvent.setup();
    const { api, change, groups } = serve("admin", {
      [`PATCH ${W}/groups/{group_id}`]: () => {
        change(groups().filter((group) => group.id !== design));
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await user.click(
      within(await row("Design")).getByRole("button", { name: "Actions for Design" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const dialog = await screen.findByRole("dialog", { name: "Rename Design" });
    await user.type(within(dialog).getByLabelText("Name"), "ers{Enter}");

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "This group is gone: someone has deleted it in the meantime.",
    );
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
    await waitFor(() => expect(api.calls(`GET ${W}/groups`)).toHaveLength(2));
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
    const { queryClient } = renderApp(path);
    await user.click(await screen.findByRole("button", { name: "Members of Design" }));
    const dialog = await screen.findByRole("dialog", { name: "Members of Design" });
    return { user, dialog, queryClient, ...served };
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

  it("adds and removes at once on the screen, and sends the changes in the order they were made", async () => {
    const added = deferred();
    const { user, dialog, api } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: async () => {
        await added.promise;
        return null;
      },
      [`DELETE ${W}/groups/{group_id}/members/{user_id}`]: () => null,
    });
    const ben = () => within(dialog).getByRole("checkbox", { name: "Ben" });

    await user.click(ben());
    // Shown before the server has answered.
    expect(ben()).toBeChecked();
    await user.click(ben());
    expect(ben()).not.toBeChecked();

    const input = { workspace_id, group_id: design, user_id: testId("UserId", 2) };
    expect(api.calls(`PUT ${W}/groups/{group_id}/members/{user_id}`)).toEqual([
      { path: input, query: {}, body: null },
    ]);
    // Taking Ben out again waits for the answer to putting him in: the other way round, he
    // would end up in the group.
    expect(api.calls(`DELETE ${W}/groups/{group_id}/members/{user_id}`)).toEqual([]);

    added.resolve();
    await waitFor(() =>
      expect(api.calls(`DELETE ${W}/groups/{group_id}/members/{user_id}`)).toEqual([
        { path: input, query: {}, body: null },
      ]),
    );
    expect(ben()).not.toBeChecked();
  });

  it("takes back only the change that was refused, not the ones made after it", async () => {
    const first = deferred();
    let asked = 0;
    const { user, dialog } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: async ({ path: { user_id } }) => {
        if (user_id !== testId("UserId", 2)) return null;
        await first.promise;
        return apiFailure("forbidden");
      },
      // Only the page's own answer arrives, so that the screen shows what this browser made of
      // the changes, and not what the server says afterwards.
      [`GET ${W}/groups`]: () => {
        asked += 1;
        return asked === 1 ? [aGroup({ member_ids: [ana, cy] })] : new Promise(() => undefined);
      },
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    await user.click(within(dialog).getByRole("checkbox", { name: "Gus" }));
    first.resolve();

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben was not added to Design.",
    );
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).not.toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: "Gus" })).toBeChecked();
  });

  it("asks for the groups again only when the last change has settled", async () => {
    const first = deferred();
    const second = deferred();
    const { user, dialog, api } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: async ({ path: { user_id } }) => {
        await (user_id === testId("UserId", 2) ? first : second).promise;
        return null;
      },
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    await user.click(within(dialog).getByRole("checkbox", { name: "Gus" }));
    first.resolve();
    await waitFor(() =>
      expect(api.calls(`PUT ${W}/groups/{group_id}/members/{user_id}`)).toHaveLength(2),
    );
    // The server's list does not hold Gus yet, and would untick him on the screen.
    expect(api.calls(`GET ${W}/groups`)).toHaveLength(1);
    expect(within(dialog).getByRole("checkbox", { name: "Gus" })).toBeChecked();

    second.resolve();
    await waitFor(() => expect(api.calls(`GET ${W}/groups`)).toHaveLength(2));
  });

  it("does not let an answer that was on its way undo a change on the screen", async () => {
    const stale = deferred();
    let asked = 0;
    const { user, dialog, queryClient } = await openMembers("admin", {
      [`GET ${W}/groups`]: async () => {
        asked += 1;
        // The first answer is the page's. The second is asked for before Ben is ticked.
        if (asked === 2) await stale.promise;
        return [aGroup({ member_ids: [ana, cy] })];
      },
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => new Promise(() => undefined),
    });
    void queryClient.invalidateQueries({ queryKey: keys.groups(workspace_id) });
    await waitFor(() => expect(asked).toBe(2));

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    stale.resolve();
    // Give the old answer every chance to arrive.
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).toBeChecked();
  });

  it("says that the group or the person is gone, in its own words", async () => {
    const { user, dialog } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => apiFailure("not_found"),
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben was not added to Design. The group or the person is gone: someone has removed one of them in the meantime.",
    );
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
  });

  // Without the members there is nobody to tick. That is a failure, not an empty list.
  it("says that the members could not be loaded, instead of that nobody matches", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`GET ${W}/groups`]: () => [aGroup({ member_ids: [ana] })],
      [`GET ${W}/members`]: () => apiFailure("unavailable"),
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Members of Design" }));
    const dialog = await screen.findByRole("dialog", { name: "Members of Design" });

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Could not load the members.",
    );
    expect(within(dialog).queryByText(/matches/)).not.toBeInTheDocument();
    expect(within(dialog).queryByLabelText("Filter people")).not.toBeInTheDocument();

    api.mock({ [`GET ${W}/members`]: () => [...family] });
    await user.click(within(dialog).getByRole("button", { name: "Try again" }));
    expect(await within(dialog).findByRole("checkbox", { name: "Ana" })).toBeChecked();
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

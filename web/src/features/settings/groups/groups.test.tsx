import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { draftsOf } from "@/lib/drafts";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { aGroup, anaAs, queryToast } from "../test-data";
import { ana, cy, design, path, row, serve, W, workspace_id } from "./groups-setup";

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

  it("has what was typed again when the dialog was closed by a slip, and not after Cancel", async () => {
    const user = userEvent.setup();
    serve("admin");
    renderApp(path);
    const open = async () => {
      await user.click(await screen.findByRole("button", { name: "New group" }));
      return within(await screen.findByRole("dialog", { name: "New group" }));
    };
    await user.type((await open()).getByLabelText("Name"), "Reviewers");
    await user.keyboard("{Escape}");
    const again = await open();
    expect(again.getByLabelText("Name")).toHaveValue("Reviewers");
    await user.click(again.getByRole("button", { name: "Cancel" }));
    expect((await open()).getByLabelText("Name")).toHaveValue("");
  });

  it("begins empty after the group was made, although the dialog was closed before the answer", async () => {
    const user = userEvent.setup();
    const answered = deferred();
    serve("admin", {
      [`POST ${W}/groups`]: async ({ body }) => {
        await answered.promise;
        return aGroup({ id: testId("GroupId", 3), name: body.name });
      },
    });
    const { unmount } = renderApp(path);
    await user.click(await screen.findByRole("button", { name: "New group" }));
    const dialog = within(await screen.findByRole("dialog", { name: "New group" }));
    await user.type(dialog.getByLabelText("Name"), "Reviewers");
    await user.click(dialog.getByRole("button", { name: "Create group" }));
    unmount();
    expect(draftsOf("form-draft")).toHaveLength(1);
    answered.resolve();
    await waitFor(() => expect(draftsOf("form-draft")).toEqual([]));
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

  // Everything in a workspace answers "not found" to somebody who was taken out of it.
  it("shows somebody who was removed from the workspace that it is gone, not a group", async () => {
    const user = userEvent.setup();
    let removed = false;
    mockApi({
      "GET /api/session": () => (removed ? signedIn({ workspaces: [] }) : anaAs("admin")),
      [`GET ${W}/groups`]: () => (removed ? apiFailure("not_found") : listOf([])),
      [`GET ${W}/members`]: () => (removed ? apiFailure("not_found") : listOf([])),
      [`POST ${W}/groups`]: () => {
        removed = true;
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New group" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Reviewers{Enter}");

    expect(await screen.findByRole("heading", { name: "Not found" })).toBeInTheDocument();
    expect(screen.queryByText(/This group is gone/)).not.toBeInTheDocument();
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

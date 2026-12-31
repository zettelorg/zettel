import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { renderApp } from "@/test/render-app";
import { settle } from "@/test/rest";

import { aGroup, anaAs, family, findToast, queryToast } from "../test-data";
import { ana, cy, design, path, serve, W, workspace_id } from "./groups-setup";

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
        return aGroup();
      },
      [`DELETE ${W}/groups/{group_id}/members/{user_id}`]: () => ({ afterwards: "stays_out" }),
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
        if (user_id !== testId("UserId", 2)) return aGroup();
        await first.promise;
        return apiFailure("forbidden");
      },
      // Only the page's own answer arrives, so that the screen shows what this browser made of
      // the changes, and not what the server says afterwards.
      [`GET ${W}/groups`]: () => {
        asked += 1;
        return asked === 1
          ? listOf([aGroup({ member_ids: [ana, cy] })])
          : new Promise(() => undefined);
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
        return aGroup();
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
        return listOf([aGroup({ member_ids: [ana, cy] })]);
      },
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => new Promise(() => undefined),
    });
    void queryClient.invalidateQueries({ queryKey: keys.groups(workspace_id) });
    await waitFor(() => expect(asked).toBe(2));

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    stale.resolve();
    // Give the old answer every chance to arrive.
    await settle();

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

  // The dialog goes with its group, and would take what it had to say with it.
  it("says in a toast what failed when the group was deleted under the open dialog", async () => {
    const { user, dialog, change } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => {
        change([]);
        return apiFailure("not_found");
      },
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(
      await findToast(
        "Ben was not added to Design. The group or the person is gone: someone has removed one of them in the meantime.",
      ),
    ).toBeInTheDocument();
  });

  it("says in a toast what failed after the dialog was closed with Done", async () => {
    const answer = deferred();
    const { user, dialog } = await openMembers("admin", {
      [`DELETE ${W}/groups/{group_id}/members/{user_id}`]: async () => {
        await answer.promise;
        return apiFailure("unavailable");
      },
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Cy" }));
    await user.click(within(dialog).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    answer.resolve();

    expect(
      await findToast(
        "We don't know if Cy was removed from Design. The server did not say. What is shown here was asked for again: check it before you do anything else.",
      ),
    ).toBeInTheDocument();
  });

  // Without the members there is nobody to tick. That is a failure, not an empty list.
  it("says that the members could not be loaded, instead of that nobody matches", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`GET ${W}/groups`]: () => listOf([aGroup({ member_ids: [ana] })]),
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

    api.mock({ [`GET ${W}/members`]: () => listOf([...family]) });
    await user.click(within(dialog).getByRole("button", { name: "Try again" }));
    expect(await within(dialog).findByRole("checkbox", { name: "Ana" })).toBeChecked();
  });

  it("takes a change back, and says so, when the server refuses", async () => {
    const { user, dialog } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => apiFailure("forbidden"),
    });

    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));

    // What was taken back and why, in one place.
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben was not added to Design. Mocked forbidden",
    );
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).not.toBeChecked();
    expect(queryToast("Mocked forbidden")).not.toBeInTheDocument();
  });

  it("reloads the groups once the server has taken a change", async () => {
    const { user, dialog, api, change } = await openMembers("admin", {
      [`PUT ${W}/groups/{group_id}/members/{user_id}`]: () => {
        change([aGroup({ member_ids: [ana, cy, testId("UserId", 2)] })]);
        return aGroup();
      },
    });
    await user.click(within(dialog).getByRole("checkbox", { name: "Ben" }));
    await waitFor(() => expect(api.calls(`GET ${W}/groups`)).toHaveLength(2));
    expect(within(dialog).getByRole("checkbox", { name: "Ben" })).toBeChecked();
    // Behind the dialog, where the list has changed as well.
    expect(await screen.findByText("3 members")).toBeInTheDocument();
  });
});

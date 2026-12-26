import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { TrashedPage } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { daysFromNow, testId } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { aPage, aSpace, ben, general, positions, workspace_id } from "@/test/sharing";
import { mockSockets } from "@/test/socket-mock";

const W = "/api/workspaces/{workspace_id}";
const P = `${W}/pages/{page_id}`;
const path = "/w/family/trash";

function trashed(n: number, title: string, changes: Partial<TrashedPage> = {}): TrashedPage {
  return {
    id: testId("PageId", n),
    title,
    icon: null,
    at: daysFromNow(-3),
    by: { user_id: ben, display_name: "Ben" },
    level: "full",
    restore: "original",
    ...changes,
  };
}

const plan = trashed(10, "Plan");
const budget = trashed(11, "Budget", { restore: "choose", level: "edit" });
const notes = trashed(12, "", { restore: "not_allowed", level: "view", by: null });
const privateSpace = aSpace({ id: testId("SpaceId", 2), name: "Private", position: positions[1] });
const readOnly = aSpace({ id: testId("SpaceId", 3), name: "Handbook", level: "view" });

function serve(pages: TrashedPage[] = [plan, budget, notes], more: MockHandlers = {}) {
  let now = pages;
  const sockets = mockSockets();
  const api = mockApi({
    "GET /api/session": () => signedIn(),
    [`GET ${W}/trash`]: () => now,
    [`GET ${W}/spaces`]: () => [aSpace(), privateSpace, readOnly],
    ...more,
  });
  return {
    api,
    sockets,
    change: (next: TrashedPage[]) => {
      now = next;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

async function restore(user: UserEvent, name: string, label = "Restore") {
  await user.click(within(await row(name)).getByRole("button", { name: `${label} ${name}` }));
}

describe("the trash", () => {
  it("lists each page with its title, when it went there and who put it there", async () => {
    serve();
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Pages in the trash of Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(4);
    expect(await row("Plan")).toHaveTextContent(/Moved to the trash 3 days ago by Ben/);
    expect(await row("Untitled")).toHaveTextContent(
      /Moved to the trash 3 days ago by somebody whose account was deleted/,
    );
  });

  it("offers no way to restore a page the reader may not change, and says why", async () => {
    serve();
    renderApp(path);
    const line = await row("Untitled");
    expect(within(line).queryByRole("button", { name: /Restore/ })).not.toBeInTheDocument();
    expect(line).toHaveTextContent("Only somebody who can edit this page can restore it.");
  });

  it("offers to delete for good only with full access", async () => {
    serve();
    renderApp(path);
    expect(
      within(await row("Plan")).getByRole("button", { name: "Actions for Plan" }),
    ).toBeInTheDocument();
    expect(
      within(await row("Budget")).queryByRole("button", { name: "Actions for Budget" }),
    ).not.toBeInTheDocument();
  });

  it("says that the trash could not be loaded instead of calling it empty", async () => {
    const user = userEvent.setup();
    let fail = true;
    serve([plan], { [`GET ${W}/trash`]: () => (fail ? apiFailure("unavailable") : [plan]) });
    renderApp(path);
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not load the trash\./);
    expect(screen.queryByText("The trash is empty")).not.toBeInTheDocument();
    fail = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await row("Plan")).toBeInTheDocument();
  });

  it("says so when it is empty", async () => {
    serve([]);
    renderApp(path);
    expect(await screen.findByText("The trash is empty")).toBeInTheDocument();
  });

  it.each(["pages_removed", "pages_changed"] as const)(
    "asks for the list again on %s",
    async (type) => {
      const { api, sockets, change } = serve([plan, budget]);
      renderApp(path);
      await row("Budget");
      const before = api.calls(`GET ${W}/trash`).length;
      change([plan]);
      act(() => {
        sockets[0]?.accept();
        sockets[0]?.deliver({ type, page_ids: [budget.id] });
      });
      await waitFor(() => expect(screen.queryByRole("row", { name: /^Budget/ })).toBeNull());
      expect(api.calls(`GET ${W}/trash`)).toHaveLength(before + 1);
    },
  );

  it("does not ask again for what changes nothing in the trash", async () => {
    const { api, sockets } = serve([plan]);
    renderApp(path);
    await row("Plan");
    const before = api.calls(`GET ${W}/trash`).length;
    act(() => {
      sockets[0]?.accept();
      sockets[0]?.deliver({ type: "favorites_changed" });
      sockets[0]?.deliver({ type: "members_changed" });
    });
    await screen.findByRole("table");
    expect(api.calls(`GET ${W}/trash`)).toHaveLength(before);
  });
});

describe("restoring a page", () => {
  it("puts it back where it was, and takes it off the list once the server has", async () => {
    const answer = deferred();
    const { api, change } = serve([plan, budget], {
      [`POST ${P}/restore`]: async () => {
        await answer.promise;
        change([budget]);
        return aPage();
      },
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Plan");

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(1));
    expect(api.calls(`POST ${P}/restore`)[0]).toMatchObject({
      path: { workspace_id, page_id: plan.id },
      body: { to: "original" },
    });
    // Still in the trash, as far as anybody knows.
    expect(await row("Plan")).toBeInTheDocument();
    answer.resolve();
    await waitFor(() => expect(screen.queryByRole("row", { name: /^Plan/ })).toBeNull());
  });

  it("asks for a place when the old one is gone, and sends it", async () => {
    const { api } = serve([budget], { [`POST ${P}/restore`]: () => aPage() });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Budget", "Restore");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    expect(dialog).toHaveTextContent("The place it was in is gone or in the trash itself");
    const send = within(dialog).getByRole("button", { name: "Restore here" });
    expect(send).toBeDisabled();
    // Only places the reader can add pages to.
    expect(within(dialog).queryByRole("radio", { name: /Handbook/ })).not.toBeInTheDocument();
    await user.click(await within(dialog).findByRole("radio", { name: "Top of General" }));
    await user.click(send);

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(1));
    expect(api.calls(`POST ${P}/restore`)[0]?.body).toEqual({
      to: "into",
      parent: { in: "space", space_id: general },
      access_change: "ask",
    });
  });

  it("asks for a place when the server says the page above is in the trash too", async () => {
    const { api } = serve([plan], {
      [`POST ${P}/restore`]: ({ body }) =>
        body.to === "original" ? apiFailure("parent_trashed") : aPage(),
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Plan");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Plan”" });
    expect(dialog).toHaveTextContent("The page it was under is in the trash too.");
    await user.click(await within(dialog).findByRole("radio", { name: "Top of Private" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(2));
    expect(api.calls(`POST ${P}/restore`)[1]?.body).toEqual({
      to: "into",
      parent: { in: "space", space_id: privateSpace.id },
      access_change: "ask",
    });
  });

  it("puts the question for a page although another restore was started after it", async () => {
    const first = deferred();
    const other = trashed(13, "Recipes");
    serve([plan, other], {
      [`POST ${P}/restore`]: async ({ path: { page_id } }) => {
        if (page_id !== plan.id) return aPage();
        await first.promise;
        return apiFailure("parent_trashed");
      },
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Plan");
    await restore(user, "Recipes");
    first.resolve();
    expect(await screen.findByRole("dialog", { name: "Restore “Plan”" })).toBeInTheDocument();
  });

  it("asks before a place that changes who can open the page, and sends the consent", async () => {
    const { api } = serve([budget], {
      [`POST ${P}/restore`]: ({ body }) =>
        body.to === "into" && body.access_change === "ask"
          ? apiFailure("access_would_change")
          : aPage(),
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await within(dialog).findByRole("radio", { name: "Top of General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));

    const confirm = await screen.findByRole("alertdialog", {
      name: "Restoring “Budget” here changes who can open it",
    });
    expect(confirm).toHaveTextContent("Everyone who can open General will be able to open it");
    expect(api.calls(`POST ${P}/restore`)).toHaveLength(1);
    await user.click(within(confirm).getByRole("button", { name: "Restore and change access" }));

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(2));
    expect(api.calls(`POST ${P}/restore`)[1]?.body).toEqual({
      to: "into",
      parent: { in: "space", space_id: general },
      access_change: "accept",
    });
  });

  it("changes nothing when the consent is refused", async () => {
    const { api } = serve([budget], {
      [`POST ${P}/restore`]: () => apiFailure("access_would_change"),
    });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await within(dialog).findByRole("radio", { name: "Top of General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    const confirm = await screen.findByRole("alertdialog");
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(`POST ${P}/restore`)).toHaveLength(1);
    expect(await row("Budget")).toBeInTheDocument();
  });

  it("says in the dialog why a place was refused", async () => {
    serve([budget], { [`POST ${P}/restore`]: () => apiFailure("page_trashed") });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await within(dialog).findByRole("radio", { name: "Top of General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "That place is in the trash itself. Choose another one.",
    );
  });

  it("says above the list why a page was not restored", async () => {
    serve([plan], { [`POST ${P}/restore`]: () => apiFailure("conflict") });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Plan");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "“Plan” was not restored. It is no longer in the trash: somebody has restored it or deleted it for good.",
    );
  });

  it("says that the places could not be loaded instead of offering none", async () => {
    serve([budget], { [`GET ${W}/spaces`]: () => apiFailure("unavailable") });
    const user = userEvent.setup();
    renderApp(path);
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      /Could not load the places a page can go to\./,
    );
    expect(within(dialog).getByRole("button", { name: "Restore here" })).toBeDisabled();
  });
});

describe("deleting for good", () => {
  it("asks first, says what is kept, and drops the line once the server has", async () => {
    const { api, change } = serve([plan, budget], {
      [`DELETE ${P}`]: () => {
        change([budget]);
        return null;
      },
    });
    const user = userEvent.setup();
    renderApp(path);
    await user.click(within(await row("Plan")).getByRole("button", { name: "Actions for Plan" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete for good…" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Delete “Plan” for good?" });
    expect(confirm).toHaveTextContent("This cannot be undone.");
    expect(confirm).toHaveTextContent(
      "Pages under it that you do not have full access to are kept",
    );
    expect(api.calls(`DELETE ${P}`)).toHaveLength(0);
    await user.click(within(confirm).getByRole("button", { name: "Delete for good" }));

    await waitFor(() => expect(screen.queryByRole("row", { name: /^Plan/ })).toBeNull());
    expect(api.calls(`DELETE ${P}`)[0]?.path).toEqual({ workspace_id, page_id: plan.id });
  });

  it("keeps the line and says why when the server refuses", async () => {
    serve([plan], { [`DELETE ${P}`]: () => apiFailure("conflict") });
    const user = userEvent.setup();
    renderApp(path);
    await user.click(within(await row("Plan")).getByRole("button", { name: "Actions for Plan" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete for good…" }));
    await user.click(await screen.findByRole("button", { name: "Delete for good" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "It is no longer in the trash: somebody has restored it or deleted it for good.",
    );
  });
});

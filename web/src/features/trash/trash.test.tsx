import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";
import { aPage, general, workspace_id } from "@/test/sharing";

import {
  budget,
  P,
  path,
  picker,
  plan,
  privateSpace,
  restore,
  row,
  serve,
  show,
  trashed,
  W,
} from "./testing";

describe("the trash", () => {
  it("lists each page with its title, when it went there and who put it there", async () => {
    serve();
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Pages in the trash of Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(3);
    expect(await row("Plan")).toHaveTextContent(/Moved to the trash 3 days ago by Ben/);
    expect(await row("Untitled")).toHaveTextContent(
      /Moved to the trash 3 days ago by an account that was deleted/,
    );
  });

  it("shows a database with the sign that it has in the sidebar", async () => {
    serve([plan, trashed(13, "Tasks", { kind: "database" })]);
    renderApp(path);
    const sign = (line: HTMLElement) => line.querySelector("svg")?.getAttribute("class");
    expect(sign(await row("Tasks"))).toContain("lucide-table-2");
    expect(sign(await row("Plan"))).toContain("lucide-file-text");
  });

  it("offers no way to restore a page the reader may not change, and says why", async () => {
    serve();
    renderApp(path);
    const line = await row("Untitled");
    expect(within(line).queryByRole("button", { name: /Restore/ })).not.toBeInTheDocument();
    expect(line).toHaveTextContent("Only an editor of this page can restore it.");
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
    serve([plan], {
      [`GET ${W}/trash`]: () => (fail ? apiFailure("unavailable") : { items: [plan], next: null }),
    });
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
      const { api, say, change } = serve([plan, budget]);
      renderApp(path);
      await row("Budget");
      const before = api.calls(`GET ${W}/trash`).length;
      change([plan]);
      // Restored or gone for good by somebody else: a page that is in the trash.
      say({ type, page_ids: [budget.id] });
      await waitFor(() => expect(screen.queryByRole("row", { name: /^Budget/ })).toBeNull());
      expect(api.calls(`GET ${W}/trash`).length).toBeGreaterThan(before);
    },
  );

  it("listens to the connection the sidebar keeps, and opens none of its own", async () => {
    const { sockets, say } = serve([plan]);
    renderApp(path);
    await row("Plan");
    say({ type: "ready" });
    await screen.findByRole("tree", { name: "Pages" });
    expect(sockets).toHaveLength(1);
  });

  it("does not ask again for what changes nothing in the trash", async () => {
    const { api, say } = serve([plan]);
    renderApp(path);
    await row("Plan");
    const before = api.calls(`GET ${W}/trash`).length;
    say({ type: "favorites_changed" });
    say({ type: "members_changed" });
    // A page somewhere else was renamed: not in the trash, so none of its business.
    for (const n of [31, 32, 33, 34, 35])
      say({ type: "pages_changed", page_ids: [testId("PageId", n)] });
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
    await show();
    await restore(user, "Plan");

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(1));
    expect(api.calls(`POST ${P}/restore`)[0]).toMatchObject({
      path: { workspace_id, page_id: plan.id },
      body: { access_change: "ask" },
    });
    // Still in the trash, as far as anybody knows.
    expect(await row("Plan")).toBeInTheDocument();
    answer.resolve();
    await waitFor(() => expect(screen.queryByRole("row", { name: /^Plan/ })).toBeNull());
  });

  it("asks for a place when the old one is gone, and sends it", async () => {
    const { api } = serve([budget], { [`POST ${P}/restore`]: () => aPage() });
    const user = userEvent.setup();
    await show();
    await restore(user, "Budget", "Restore");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    expect(dialog).toHaveTextContent("The place it was in is gone or in the trash itself");
    const send = within(dialog).getByRole("button", { name: "Restore here" });
    expect(send).toBeDisabled();
    const places = await picker(dialog);
    // Only places the reader can add pages to can be picked.
    await user.click(await places.findByRole("treeitem", { name: "Handbook" }));
    expect(send).toBeDisabled();
    await user.click(places.getByRole("treeitem", { name: "General" }));
    expect(dialog).toHaveTextContent("It will go to the top of General.");
    await user.click(send);

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(1));
    expect(api.calls(`POST ${P}/restore`)[0]?.body).toEqual({
      space_id: general,
      position: "last",
      access_change: "ask",
    });
  });

  it("asks for a place when the server says the page above is in the trash too", async () => {
    const { api } = serve([plan], {
      [`POST ${P}/restore`]: ({ body }) =>
        body.space_id === undefined ? apiFailure("parent_trashed") : aPage(),
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Plan");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Plan”" });
    expect(dialog).toHaveTextContent("The page it was under is in the trash too.");
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: "Private" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(2));
    expect(api.calls(`POST ${P}/restore`)[1]?.body).toEqual({
      space_id: privateSpace.id,
      position: "last",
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
    await show();
    await restore(user, "Plan");
    await restore(user, "Recipes");
    first.resolve();
    expect(await screen.findByRole("dialog", { name: "Restore “Plan”" })).toBeInTheDocument();
  });

  it("asks before a place that changes who can open the page, and sends the consent", async () => {
    const { api } = serve([budget], {
      [`POST ${P}/restore`]: ({ body }) =>
        body.space_id !== undefined && body.access_change === "ask"
          ? apiFailure("access_would_change")
          : aPage(),
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: "General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));

    const confirm = await screen.findByRole("alertdialog", {
      name: "Restore “Budget” to General?",
    });
    expect(confirm).toHaveTextContent(
      "Everyone who can open General will be able to open this page.",
    );
    expect(api.calls(`POST ${P}/restore`)).toHaveLength(1);
    await user.click(within(confirm).getByRole("button", { name: "Restore" }));

    await waitFor(() => expect(api.calls(`POST ${P}/restore`)).toHaveLength(2));
    expect(api.calls(`POST ${P}/restore`)[1]?.body).toEqual({
      space_id: general,
      position: "last",
      access_change: "accept",
    });
  });

  it("changes nothing when the consent is refused", async () => {
    const { api } = serve([budget], {
      [`POST ${P}/restore`]: () => apiFailure("access_would_change"),
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: "General" }));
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
    await show();
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: "General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "That place is in the trash itself. Choose another one.",
    );
  });

  it("says above the list why a page was not restored", async () => {
    serve([plan], { [`POST ${P}/restore`]: () => apiFailure("conflict") });
    const user = userEvent.setup();
    await show();
    await restore(user, "Plan");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "“Plan” was not restored. It is no longer in the trash: somebody has restored it or deleted it for good.",
    );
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

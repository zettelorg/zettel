import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { OrphanedAccess, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { emptySettings } from "@/test/settings";
import { ben, workspace_id } from "@/test/sharing";
import { mockSockets } from "@/test/socket-mock";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/orphans";

const ofPage: OrphanedAccess = {
  access_list_id: testId("AccessListId", 1),
  place: { kind: "page", page_id: testId("PageId", 10) },
  last_owner: { user_id: ben, display_name: "Ben" },
  page_count: 3,
};
const ofSpace: OrphanedAccess = {
  access_list_id: testId("AccessListId", 2),
  place: { kind: "space", space_id: testId("SpaceId", 4) },
  last_owner: null,
  page_count: 1,
};

function serve(role: WorkspaceRole, orphans = [ofPage, ofSpace], more: MockHandlers = {}) {
  let now = orphans;
  // The sidebar listens to the workspace. Nothing is said on it here.
  mockSockets();
  const api = mockApi({
    ...emptySettings,
    "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role })] }),
    [`GET ${W}/orphans`]: () => listOf(now),
    ...more,
  });
  return {
    api,
    change: (next: OrphanedAccess[]) => {
      now = next;
    },
  };
}

const row = (name: RegExp) => screen.findByRole("row", { name });

describe("pages without an owner", () => {
  it("lists each by id and kind, with its last owner and how many pages it holds", async () => {
    serve("admin");
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Pages without an owner in Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(3);

    const page = await row(/^A page and what is under it/);
    expect(page).toHaveTextContent(testId("PageId", 10));
    expect(page).toHaveTextContent("Ben");
    expect(page).toHaveTextContent("3 pages");

    const space = await row(/^A space/);
    expect(space).toHaveTextContent(testId("SpaceId", 4));
    expect(space).toHaveTextContent("Not known");
    expect(space).toHaveTextContent("1 page");
  });

  it("says why no title is shown", async () => {
    serve("admin");
    renderApp(path);
    expect(
      await screen.findByText(/An admin can take it over here\. Titles are not shown\./),
    ).toBeInTheDocument();
  });

  it("is for admins: a member is told so, and nothing is asked for", async () => {
    const { api } = serve("member");
    renderApp(path);
    expect(
      await screen.findByText(
        /Only admins and owners of Family can see and take over pages without an owner\./,
      ),
    ).toBeInTheDocument();
    expect(api.calls(`GET ${W}/orphans`)).toHaveLength(0);
  });

  it("says that the list could not be loaded instead of saying there are none", async () => {
    serve("admin", [], { [`GET ${W}/orphans`]: () => apiFailure("unavailable") });
    renderApp(path);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Could not load the pages without an owner\./,
    );
    expect(screen.queryByText("Every page has an owner")).not.toBeInTheDocument();
  });

  it("says so when every page has an owner", async () => {
    serve("owner", []);
    renderApp(path);
    expect(await screen.findByText("Every page has an owner")).toBeInTheDocument();
  });
});

describe("taking over", () => {
  async function ask(user: ReturnType<typeof userEvent.setup>) {
    const line = await row(/^A page and what is under it/);
    await user.click(within(line).getByRole("button", { name: /^Take over/ }));
    return screen.findByRole("dialog", { name: "Take over 3 pages?" });
  }

  it("needs a reason, sends exactly it, and drops the line once the server has", async () => {
    const user = userEvent.setup();
    const { api, change } = serve("admin", [ofPage, ofSpace], {
      [`POST ${W}/orphans/{access_list_id}/takeover`]: () => {
        change([ofSpace]);
        return null;
      },
    });
    renderApp(path);
    const form = await ask(user);
    expect(form).toHaveTextContent(
      "The audit log of Family records that you did, with your reason.",
    );
    const send = within(form).getByRole("button", { name: "Take over" });
    expect(send).toBeDisabled();
    await user.type(within(form).getByLabelText("Reason"), " Ben left, the team needs these ");
    await user.click(send);

    await waitFor(() => expect(screen.queryByRole("row", { name: /^A page/ })).toBeNull());
    expect(api.calls(`POST ${W}/orphans/{access_list_id}/takeover`)[0]).toMatchObject({
      path: { workspace_id, access_list_id: ofPage.access_list_id },
      body: { reason: "Ben left, the team needs these" },
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("says that somebody has full access again instead of taking over", async () => {
    const user = userEvent.setup();
    serve("admin", [ofPage], {
      [`POST ${W}/orphans/{access_list_id}/takeover`]: () => apiFailure("not_found"),
    });
    renderApp(path);
    const form = await ask(user);
    await user.type(within(form).getByLabelText("Reason"), "Cleaning up");
    await user.click(within(form).getByRole("button", { name: "Take over" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "Somebody has full access to these pages again, so there is nothing to take over.",
    );
  });

  it("names what is taken over by its id and its last owner, never by a title", async () => {
    const user = userEvent.setup();
    serve("admin", [ofPage]);
    renderApp(path);
    const form = await ask(user);
    expect(form).toHaveTextContent(
      `A page and what is under it, ${testId("PageId", 10)}. Its last owner was Ben.`,
    );
  });

  it("asks to take over a space as a space, however many pages it holds", async () => {
    const user = userEvent.setup();
    serve("admin", [{ ...ofSpace, page_count: 0 }]);
    renderApp(path);
    await user.click(within(await row(/^A space/)).getByRole("button", { name: /^Take over/ }));
    expect(
      await screen.findByRole("dialog", { name: "Take over this space?" }),
    ).toBeInTheDocument();
  });

  it("says that it is not known whether the takeover happened when no answer came", async () => {
    const user = userEvent.setup();
    serve("admin", [ofPage], {
      [`POST ${W}/orphans/{access_list_id}/takeover`]: () => {
        throw new TypeError("Failed to fetch");
      },
    });
    renderApp(path);
    const form = await ask(user);
    await user.type(within(form).getByLabelText("Reason"), "Cleaning up");
    await user.click(within(form).getByRole("button", { name: "Take over" }));
    const alert = await within(form).findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if this went through.");
    expect(alert).not.toHaveTextContent("Nothing was taken over");
    expect(alert).not.toHaveTextContent(/try again|connection/i);
  });

  it("keeps the reason and says what is wrong with it when the server refuses it", async () => {
    const user = userEvent.setup();
    serve("admin", [ofPage], {
      [`POST ${W}/orphans/{access_list_id}/takeover`]: () =>
        apiFailure("bad_request", { field: "reason", message: "a reason is a single line" }),
    });
    renderApp(path);
    const form = await ask(user);
    await user.type(within(form).getByLabelText("Reason"), "Cleaning up");
    await user.click(within(form).getByRole("button", { name: "Take over" }));
    expect(await within(form).findByText("A reason is a single line")).toBeInTheDocument();
    expect(within(form).getByLabelText("Reason")).toHaveValue("Cleaning up");
  });
});

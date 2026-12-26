import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { anaAs, anEntry, findToast } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/audit";
const workspace_id = testId("WorkspaceId", 1);

const first = anEntry(3, {
  action: "member_removed",
  subject: testId("UserId", 3),
  subject_name: "Cy",
  detail: null,
});
const second = anEntry(2, { action: "group_created", detail: "Design" });
const third = anEntry(1, { action: "workspace_renamed", detail: "Family" });

describe("the audit log of a workspace", () => {
  // Cy was removed, so no list of members has the name any more: the entry brings it.
  it("tells each entry as a sentence, with the names the entries bring", async () => {
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`GET ${W}/audit`]: () => ({ entries: [first, second], next: null }),
    });
    renderApp(path);

    const table = await screen.findByRole("table", { name: "Audit log of Family" });
    expect(
      await within(table).findByRole("rowheader", { name: "Ana removed Cy from the workspace." }),
    ).toBeInTheDocument();
    expect(
      within(table).getByRole("rowheader", { name: "Ana created the group Design." }),
    ).toBeInTheDocument();
    expect(within(table).getAllByRole("row")).toHaveLength(3);
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
  });

  it("loads the next page from where the last one ended, until there is no more", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/session": () => anaAs("owner"),
      [`GET ${W}/audit`]: ({ query }) =>
        query["before"] === undefined
          ? { entries: [first, second], next: second.id }
          : { entries: [third], next: null },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Load more" }));

    expect(
      await screen.findByRole("rowheader", { name: "Ana renamed the workspace to Family." }),
    ).toBeInTheDocument();
    expect(screen.getAllByRole("row")).toHaveLength(4);
    expect(api.calls(`GET ${W}/audit`)).toEqual([
      { path: { workspace_id }, query: {}, body: null },
      { path: { workspace_id }, query: { before: second.id }, body: null },
    ]);
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument(),
    );
    expect(screen.getByText("That is everything.")).toBeInTheDocument();
  });

  it("keeps what is shown when the next page cannot be loaded", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/session": () => anaAs("owner"),
      [`GET ${W}/audit`]: ({ query }) =>
        query["before"] === undefined
          ? { entries: [first], next: first.id }
          : apiFailure("unavailable"),
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Load more" }));

    expect(await findToast("Something went wrong on the server. Try again.")).toBeInTheDocument();
    expect(screen.getAllByRole("row")).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Load more" })).toBeEnabled();
  });

  it("says through which API token a program did it, next to who it did it for", async () => {
    const byProgram = anEntry(5, {
      action: "group_created",
      detail: "Design",
      via: { kind: "mcp", token: "Claude Code on the laptop" },
    });
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`GET ${W}/audit`]: () => ({ entries: [byProgram, second], next: null }),
    });
    renderApp(path);

    const table = await screen.findByRole("table", { name: "Audit log of Family" });
    const [, program, person] = within(table).getAllByRole("row");
    expect(program).toHaveTextContent(
      "Ana created the group Design.Through the API token “Claude Code on the laptop”, as an AI client.",
    );
    expect(person).not.toHaveTextContent("Through");
  });

  it("says that an account was deleted when the entry cannot name it", async () => {
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`GET ${W}/audit`]: () => ({ entries: [{ ...first, subject_name: null }], next: null }),
    });
    renderApp(path);
    expect(
      await screen.findByRole("rowheader", {
        name: "Ana removed an account that was deleted from the workspace.",
      }),
    ).toBeInTheDocument();
  });

  it("says what will be listed while nothing is", async () => {
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`GET ${W}/audit`]: () => ({ entries: [], next: null }),
    });
    renderApp(path);
    expect(await screen.findByText("Nothing has been logged yet")).toBeInTheDocument();
  });
});

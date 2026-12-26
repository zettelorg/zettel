import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AuditEntry } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

const path = "/admin/audit";
const ben = testId("UserId", 2);

function anEntry(n: number, changes: Partial<AuditEntry>): AuditEntry {
  return {
    id: testId("AuditEntryId", n),
    at: testTime("2026-12-20T10:00:00Z"),
    actor: { user_id: testId("UserId", 1), display_name: "Ana" },
    action: "user_disabled",
    subject: ben,
    detail: null,
    ...changes,
  };
}

const users = [
  {
    id: ben,
    email: "ben@example.org",
    display_name: "Ben",
    instance_role: "user",
    account: { status: "enabled" },
    created_at: testTime("2026-01-05T08:00:00Z"),
    last_seen_at: null,
  } as const,
];

describe("the audit log of the server", () => {
  it("tells each entry as a sentence, with names from the list of accounts", async () => {
    mockApi({
      "GET /api/session": () => signedIn({ instance_role: "admin" }),
      "GET /api/admin/users": () => [...users],
      "GET /api/admin/audit": () => ({
        entries: [
          anEntry(3, {}),
          anEntry(2, { action: "password_reset", actor: null, subject: testId("UserId", 77) }),
          anEntry(1, { action: "user_made_admin", actor: null }),
        ],
        next: null,
      }),
    });
    renderApp(path);

    const table = await screen.findByRole("table", { name: "Audit log of this server" });
    expect(
      await within(table).findByRole("rowheader", { name: "Ana disabled the account of Ben." }),
    ).toBeInTheDocument();
    expect(
      within(table).getByRole("rowheader", {
        name: "An account that was deleted chose a new password with a reset link.",
      }),
    ).toBeInTheDocument();
    expect(
      within(table).getByRole("rowheader", {
        name: "Someone at the command line, or a deleted account, made Ben a server admin.",
      }),
    ).toBeInTheDocument();
  });

  it("loads older entries from where the page ended", async () => {
    const user = userEvent.setup();
    const newer = anEntry(2, {});
    const api = mockApi({
      "GET /api/session": () => signedIn({ instance_role: "admin" }),
      "GET /api/admin/users": () => [...users],
      "GET /api/admin/audit": ({ query }) =>
        query["before"] === undefined
          ? { entries: [newer], next: newer.id }
          : { entries: [anEntry(1, { action: "user_enabled" })], next: null },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Load more" }));

    expect(
      await screen.findByRole("rowheader", { name: "Ana enabled the account of Ben again." }),
    ).toBeInTheDocument();
    expect(api.calls("GET /api/admin/audit")).toEqual([
      { path: null, query: {}, body: null },
      { path: null, query: { before: newer.id }, body: null },
    ]);
  });
});

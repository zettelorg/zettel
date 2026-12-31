import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import type { AdminUser } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";

/** What the tests of the accounts page share: five accounts, the server, and a row's menu. */
export const path = "/admin/users";
export const secret = "ef".repeat(32);
export const url = `https://notes.example.org/reset#${secret}`;

export function aUser(n: number, changes: Partial<AdminUser> = {}): AdminUser {
  return {
    id: testId("UserId", n),
    email: "ana@example.org",
    display_name: "Ana",
    instance_role: "admin",
    account: { status: "enabled" },
    created_at: testTime("2026-01-05T08:00:00Z"),
    last_seen_at: daysFromNow(0),
    ...changes,
  };
}

export const ana = aUser(1);
export const ben = aUser(2, {
  display_name: "Ben",
  email: "ben@example.org",
  instance_role: "user",
  last_seen_at: daysFromNow(-3),
});
export const cy = aUser(3, {
  display_name: "Cy",
  email: "cy@example.org",
  instance_role: "user",
  account: { status: "disabled", at: daysFromNow(-1), by: "admin" },
  last_seen_at: null,
});
export const dee = aUser(4, { display_name: "Dee", email: "dee@example.org" });
export const eli = aUser(5, {
  display_name: "Eli",
  email: "eli@example.org",
  instance_role: "admin_by_provider",
});

export function serve(more: MockHandlers = {}) {
  let users = [ana, ben, cy, dee];
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/users": () => listOf(users),
    ...more,
  });
  return {
    api,
    change: (next: AdminUser[]) => {
      users = next;
    },
  };
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

export async function actionsFor(user: UserEvent, name: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  return (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
}

export async function act(user: UserEvent, name: string, action: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  await user.click(await screen.findByRole("menuitem", { name: action }));
}

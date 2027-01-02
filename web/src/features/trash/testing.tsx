import { act, screen, waitFor, within } from "@testing-library/react";
import { type UserEvent } from "@testing-library/user-event";
import { expect } from "vitest";

import type { TrashedPage } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { ana, aSpace, ben, positions } from "@/test/sharing";
import { setClientHeight } from "@/test/dom";
import { mockSockets } from "@/test/socket-mock";

export const W = "/api/workspaces/{workspace_id}";
export const P = `${W}/pages/{page_id}`;
export const path = "/w/family/trash";

export function trashed(n: number, title: string, changes: Partial<TrashedPage> = {}): TrashedPage {
  return {
    id: testId("PageId", n),
    title,
    icon: null,
    kind: "page",
    at: daysFromNow(-3),
    by: { user_id: ben, display_name: "Ben" },
    level: "full",
    restore: "original",
    ...changes,
  };
}

export const plan = trashed(10, "Plan");
export const budget = trashed(11, "Budget", { restore: "choose", level: "edit" });
export const notes = trashed(12, "", { restore: "not_allowed", level: "view", by: null });
export const privateSpace = aSpace({
  id: testId("SpaceId", 2),
  kind: { kind: "private", owner: ana },
  name: "Private",
  sort_key: positions[1],
});
export const readOnly = aSpace({ id: testId("SpaceId", 3), name: "Handbook", level: "view" });

/** The server of the test that runs, for `show`. */
let served: { sockets: unknown[]; say: (event: object) => void } | undefined;

/** Opens the trash with the sidebar's pages loaded, which the place picker shows. */
export async function show() {
  renderApp(path);
  await waitFor(() => expect(served?.sockets.length).toBeGreaterThan(0));
  served?.say({ type: "ready" });
}

export function serve(pages: TrashedPage[] = [plan, budget, notes], more: MockHandlers = {}) {
  let now = pages;
  const sockets = mockSockets();
  const api = mockApi({
    "GET /api/session": () => signedIn(),
    [`GET ${W}/trash`]: () => ({ items: now, next: null }),
    // The question before a restore that changes access asks who the page itself is shared with.
    [`GET ${P}/access`]: () => ({
      mode: "inherited",
      mine: { level: "full", source: { from: "here" } },
      entries: [],
    }),
    [`GET ${W}/spaces`]: () => listOf([aSpace(), privateSpace, readOnly]),
    [`GET ${W}/tree`]: () => ({ items: [], next: null }),
    [`GET ${W}/favorites`]: () => listOf([]),
    [`GET ${W}/recent`]: () => listOf([]),
    ...more,
  });
  served = { sockets, say: (event: object) => say(event) };
  /** Says something on the connection of the workspace, which is the only one. */
  const say = (event: object) => {
    act(() => {
      for (const socket of sockets) {
        socket.accept();
        socket.deliver(event);
      }
    });
  };
  return {
    api,
    sockets,
    say,
    change: (next: TrashedPage[]) => {
      now = next;
    },
  };
}

/** The place picker of the restore dialog, with room for its rows, which jsdom does not give. */
export async function picker(dialog: HTMLElement) {
  const tree = await within(dialog).findByRole("tree", { name: "Where to" });
  const scroller = tree.parentElement;
  if (scroller === null) throw new Error("the picker has no scroller");
  act(() => {
    setClientHeight(scroller, 300);
  });
  return within(tree);
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

export async function restore(user: UserEvent, name: string, label = "Restore") {
  await user.click(within(await row(name)).getByRole("button", { name: `${label} ${name}` }));
}

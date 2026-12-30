import { screen, waitFor } from "@testing-library/react";
import { expect } from "vitest";

import type { PageNode, RecentPage } from "@/api/types";
import { daysFromNow, testId } from "@/test/ids";
import { aChild, aDetached, aNode, atTop, whereIs } from "@/test/pages";
import { openApp, W, type Opening } from "@/test/workspace";

/** What the tests of the switcher on screen share: a few pages, and the switcher opened. */

export const architecture = aNode(1, { title: "Architecture" });
export const acks = aChild(2, 1, { title: "Save acknowledgements" });
export const backup = aNode(3, { title: "Backup and restore", icon: "🌱" });
export const packing = aNode(4, { title: "Packing list", ...atTop(testId("SpaceId", 2)) });
export const shared = aDetached(5, { title: "Shared plan" });
export const pages = [architecture, acks, backup, packing, shared];

export const visit = (page: PageNode, daysAgo: number): RecentPage => ({
  page_id: page.id,
  visited_at: daysFromNow(-daysAgo),
  score_milli: 1000,
});

/** Opens the workspace, waits for its pages, and opens the switcher with its key. */
export async function openSwitcher(opening: Partial<Opening> = {}) {
  const app = await openApp({ pages, ...opening });
  await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
  await waitFor(() => expect(app.api.calls(`GET ${W}/tree`)).not.toHaveLength(0));
  // The answers of the first questions are on their way: let them land before anything is counted.
  await waitFor(() => expect(app.queryClient.isFetching()).toBe(0));
  await app.user.keyboard("{Control>}k{/Control}");
  const box = await screen.findByRole("combobox", { name: "Find a page" });
  await waitFor(() => expect(box).toHaveFocus());
  return { ...app, box };
}

/** What is listed, but for the entry that makes a page of the text, which is always the last. */
export const options = () =>
  screen
    .queryAllByRole("option")
    .map((option) => option.textContent)
    .filter((text) => !text.startsWith("New page “"));
export const highlighted = () =>
  document.querySelector("[role=option][aria-selected=true]")?.textContent ?? "";
export const group = (name: string) => screen.getByRole("group", { name });

export function pageOf(node: PageNode) {
  return {
    ...node,
    state: { state: "live" } as const,
    created_by: null,
    created_at: node.updated_at,
    ...whereIs(node),
  };
}

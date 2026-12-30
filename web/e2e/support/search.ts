import { expect, type Page } from "@playwright/test";

import { call, read, workspaceId } from "./app.ts";

/** What the browser tests of search share: the switcher's parts, and answers that a test gives. */

export const SEARCH = "**/api/workspaces/*/search";
const W = "/api/workspaces/{workspace_id}";

export const box = (page: Page) => page.getByRole("combobox", { name: "Find a page" });
export const group = (page: Page, name: string) => page.getByRole("group", { name });
export const inText = (page: Page) => group(page, "In page text").getByRole("option");
export const selected = (page: Page) => page.getByRole("option", { selected: true });
/**
 * One of the lines under the list, by its words. A screen reader is told the same sentence in
 * another place, which this does not look at.
 */
export const line = (page: Page, words: string) =>
  page.getByRole("dialog", { name: "Find a page" }).locator("p").filter({ hasText: words });

export async function openSwitcher(page: Page): Promise<void> {
  await page.keyboard.press("Control+k");
  await expect(box(page)).toBeFocused();
}

/** The pages of the workspace as the tree has them, by title. */
export async function nodes(page: Page): Promise<Map<string, unknown>> {
  const workspace_id = await workspaceId(page, "family");
  const { body } = await call(page, `GET ${W}/tree`, { path: { workspace_id }, query: {} });
  const list: unknown =
    typeof body === "object" && body !== null && "pages" in body ? body.pages : [];
  const all: unknown[] = Array.isArray(list) ? list : [];
  return new Map(all.map((node) => [read(node, "title"), node]));
}

export const plain = (text: string) => [{ text, emphasis: "plain" }];
export const marked = (before: string, found: string, after: string) => [
  { text: before, emphasis: "plain" },
  { text: found, emphasis: "matched" },
  { text: after, emphasis: "plain" },
];

/** A hit as the server sends one, for a page that is there. */
export const hit = (node: unknown, more: object = {}) => ({
  page: node,
  title: plain(read(node, "title")),
  name: null,
  path: [{ step: "space", name: "General" }],
  snippet: null,
  reason: { why: "as_typed" },
  certainty: "complete",
  coverage: "whole",
  url: "https://notes.example.org/",
  ...more,
});

/** A door for answers: what a route holds at it goes on when the test opens it, and not after some time. */
export function door() {
  let open: () => void = () => undefined;
  const opened = new Promise<void>((resolve) => {
    open = resolve;
  });
  return { opened, open };
}

/** Answers every search of this page with `hits`, and keeps what was asked. */
export async function answer(page: Page, hits: (asked: unknown) => unknown[]) {
  const asked: unknown[] = [];
  await page.unroute(SEARCH);
  await page.route(SEARCH, async (route) => {
    const sent: unknown = route.request().postDataJSON();
    asked.push(sent);
    await route.fulfill({
      json: { hits: hits(sent), read_as: [], index: { index: "ready" }, next: null },
    });
  });
  return asked;
}

/**
 * Holds every search of this page back until the result is called, and answers them with `hits`
 * then: a server that takes as long as the test says, and no clock.
 */
export async function holdAnswer(page: Page, hits: () => unknown[]): Promise<() => void> {
  let release: () => void = () => undefined;
  const released = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.unroute(SEARCH);
  await page.route(SEARCH, async (route) => {
    await released;
    await route.fulfill({
      json: { hits: hits(), read_as: [], index: { index: "ready" }, next: null },
    });
  });
  return release;
}

/** A search for some words, as the app sends one that nobody has narrowed by anything but tags. */
export const searchFor = (text: string, tag_ids: string[] = []) => ({
  text,
  typing: "complete" as const,
  below_page_ids: [],
  space_ids: [],
  tag_ids,
  tags: [],
  created_by_ids: [],
  title_only: false,
  sort: "best" as const,
});

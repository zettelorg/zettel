import { expect, type Page } from "@playwright/test";

import type { SearchHit, SearchRequest, SearchResponse, TextPart } from "../../src/api/types.ts";
import { at, call, itemsIn, type Plain, read, workspaceId } from "./app.ts";

/** What the browser tests of search share: the switcher's parts, and answers that a test gives. */

export const SEARCH = "**/api/workspaces/*/search";
const W = "/api/workspaces/{workspace_id}";

export const box = (page: Page) => page.getByRole("combobox", { name: "Find a page" });
export const group = (page: Page, name: string) => page.getByRole("group", { name, exact: true });
/** The pages that were found, by this browser and by the server: one list. */
export const pagesFound = (page: Page) => group(page, "Pages").getByRole("option");
/** What the server found after everything else was on screen. */
export const foundLate = (page: Page) => group(page, "More pages").getByRole("option");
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
  const all = itemsIn(body);
  return new Map(all.map((node) => [read(node, "title"), node]));
}

type Hit = Plain<SearchHit>;

export const marked = (before: string, found: string, after: string): Plain<TextPart>[] => [
  { text: before, emphasis: "plain" },
  { text: found, emphasis: "matched" },
  { text: after, emphasis: "plain" },
];

/** A hit as the server sends one, for a page at the top of a space that is there. */
export const hit = (node: unknown, more: Partial<Hit> = {}): Hit => ({
  id: read(node, "id"),
  title: read(node, "title"),
  kind: "page",
  parent_page_id: null,
  space_id: read(node, "space_id"),
  in_space_id: read(node, "in_space_id"),
  detached: false,
  sort_key: read(node, "sort_key"),
  other_names: [],
  icon: null,
  level: "full",
  updated_at: read(node, "updated_at"),
  edited_by: null,
  is_public: false,
  title_parts: [{ text: read(node, "title"), emphasis: "plain" }],
  found_as: null,
  path: [{ step: "space", name: "General" }],
  snippet: null,
  reason: { why: "as_typed" },
  certainty: "complete",
  coverage: "whole",
  found_in: ["title"],
  words: 40,
  url: "https://notes.example.org/",
  ...more,
});

/** An answer of the server with these pages, from an index that is ready. */
export const found = (items: Hit[], next: string | null = null): Plain<SearchResponse> => ({
  items,
  read_as: [],
  query: { ignored: [], excluded: [], not_found: [] },
  complete: { counted: "all", pages: items.length },
  index: { index: "ready" },
  meaning: "off",
  next,
});

/** What a search was sent with under `key`, or `undefined`. */
export const askedFor = (sent: unknown, key: keyof SearchRequest): unknown => at(sent, key);

/** A door for answers: what a route holds at it goes on when the test opens it, and not after some time. */
export function door() {
  let open: () => void = () => undefined;
  const opened = new Promise<void>((resolve) => {
    open = resolve;
  });
  return { opened, open };
}

/** Answers every search of this page with `hits`, and keeps what was asked. */
export async function answer(page: Page, hits: (asked: unknown) => Hit[]) {
  const asked: unknown[] = [];
  await page.unroute(SEARCH);
  await page.route(SEARCH, async (route) => {
    const sent: unknown = route.request().postDataJSON();
    asked.push(sent);
    await route.fulfill({ json: found(hits(sent)) });
  });
  return asked;
}

/**
 * Holds every search of this page back until the result is called, and answers them with `hits`
 * then: a server that takes as long as the test says, and no clock.
 */
export async function holdAnswer(page: Page, hits: () => Hit[]): Promise<() => void> {
  let release: () => void = () => undefined;
  const released = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.unroute(SEARCH);
  await page.route(SEARCH, async (route) => {
    await released;
    await route.fulfill({ json: found(hits()) });
  });
  return release;
}

/**
 * Answers searches with `items`, and with the pages that mean the same as `similar` once the result
 * is called: they are asked for by a search of its own, for whole words.
 */
export async function holdSimilar(page: Page, items: () => Hit[], similar: () => Hit[]) {
  const { opened, open } = door();
  await page.unroute(SEARCH);
  await page.route(SEARCH, async (route) => {
    const answer = found(items());
    const isWhole = at(route.request().postDataJSON(), "typing") === "complete";
    if (isWhole) await opened;
    const json = isWhole
      ? { ...answer, meaning: "ready", similar: similar() }
      : { ...answer, meaning: "not_asked" };
    await route.fulfill({ json });
  });
  return open;
}

/** What the server says of pages that mean the same as `asked`. */
export async function similarTo(
  page: Page,
  workspace_id: string,
  asked: ReturnType<typeof searchFor>,
) {
  const { body } = await call(page, `POST ${W}/search`, { path: { workspace_id }, body: asked });
  const similar = at(body, "similar");
  const pages: unknown[] = Array.isArray(similar) ? similar : [];
  return { meaning: read(body, "meaning"), similar: pages.map((found) => read(found, "id")) };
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
  created_by: [],
  title_only: false,
  sort: "best" as const,
});

import { expect, type Page } from "@playwright/test";

import { call, read } from "./app.ts";

const THREADS = "/api/workspaces/{workspace_id}/pages/{page_id}/threads";

/** The page that a thread is on. */
export interface Where {
  workspace_id: string;
  page_id: string;
}

const said = (words: string) => [{ type: "text" as const, text: words, marks: [] }];

/** Starts a thread about the whole page in the name of the person of `page`, and answers with its id. */
export async function startThread(page: Page, path: Where, words: string): Promise<string> {
  const { status, body } = await call(page, `POST ${THREADS}`, {
    path,
    body: { text: said(words) },
  });
  expect(status, JSON.stringify(body)).toBe(201);
  return read(body, "id");
}

/** Starts a thread about some words of the page, and answers with its id. */
export async function startThreadOn(
  page: Page,
  path: Where,
  quote: string,
  words: string,
): Promise<string> {
  const { status, body } = await call(
    page,
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/comments",
    { path, body: { quote, markdown: words } },
  );
  expect(status, JSON.stringify(body)).toBe(201);
  return read(body, "thread_id");
}

/** Answers in a thread in the name of the person of `page`. */
export async function answerIn(page: Page, path: Where, thread_id: string, words: string) {
  const { status, body } = await call(page, `POST ${THREADS}/{thread_id}/comments`, {
    path: { ...path, thread_id },
    body: { text: said(words) },
  });
  expect(status, JSON.stringify(body)).toBe(201);
}

/** Resolves a thread in the name of the person of `page`. */
export async function resolveThread(page: Page, path: Where, thread_id: string): Promise<void> {
  const { status, body } = await call(page, `PUT ${THREADS}/{thread_id}/state`, {
    path: { ...path, thread_id },
    body: { state: "resolved" },
  });
  expect(status, JSON.stringify(body)).toBe(200);
}

/** The room under the title of the open page. */
export const onPage = (page: Page) => page.getByRole("region", { name: "Comments on this page" });

/** The panel with all comments of the open page, beside it or as a sheet under it. */
export const panel = (page: Page) => page.getByRole("complementary", { name: "Comments" });

/**
 * Opens that panel with its button, whatever number the button shows: "Comments, 2 open" in the
 * top bar, and "Comments 2 open" under the title of a narrow screen, where it shows its word.
 */
export async function openPanel(page: Page) {
  await page.getByRole("button", { name: /^Comments(,? \d|$)/ }).click();
  await expect(panel(page).getByRole("tab", { name: "Open" })).toBeVisible();
  return panel(page);
}

/** A thread by the name that a screen reader hears, anywhere in `part`. */
export const thread = (part: ReturnType<typeof panel>, name: string | RegExp) =>
  part.getByRole("article", { name });

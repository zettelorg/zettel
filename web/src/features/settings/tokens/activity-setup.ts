import { screen, within } from "@testing-library/react";

import { parseText } from "@/api/boundary";
import type { Day, PageNode, TokenActivity, TokenReads } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aChild, aNode } from "@/test/pages";
import { aPage, engineering, mine, openApp, P, W } from "@/test/workspace";

import { around, backup, path, unused } from "./tokens-setup";

/** What the tests of the activity share: three pages, one in the trash, lines and the list. */
export const workspace_id = testId("WorkspaceId", 1);
export const soups = aNode(1, { title: "Soups" });
export const stews = aChild(2, 1, { title: "Stews" });
export const archive = aNode(3, { title: "Archive" });
export const trashed = aNode(7, { title: "Old plan" });
export const gone = testId("PageId", 9);

export function did(n: number, changes: Partial<TokenActivity> = {}): TokenActivity {
  return {
    id: testId("TokenActivityId", n),
    at: testTime("2026-12-20T10:00:00Z"),
    token_id: backup.id,
    token_name: backup.name,
    via: "mcp",
    operation: "create_page",
    subject: soups.id,
    page_count: null,
    moved_from: null,
    was: null,
    outcome: { kind: "done" },
    attempts: 1,
    ...changes,
  };
}

export function day(text: string): Day {
  const parsed = parseText("Day", text);
  if (parsed === null) throw new Error(`"${text}" is no day`);
  return parsed;
}

export interface Scene {
  /** In the place of `soups`, for a page that has something else by now. */
  pages?: PageNode[];
  entries?: TokenActivity[];
  reads?: TokenReads[];
  more?: MockHandlers;
}

export function open({ pages = [soups], entries = [], reads = [], more = {} }: Scene) {
  return openApp({
    pages: [...pages, stews, archive],
    spaces: [engineering, mine],
    at: path,
    more: {
      ...around,
      [`GET ${W}/tokens`]: () => listOf([backup, unused]),
      [`GET ${W}/spaces`]: () => listOf([engineering, mine]),
      [`GET ${W}/token-activity`]: () => ({ items: entries, next: null }),
      [`GET ${W}/token-reads`]: () => listOf(reads),
      // A page that is not in the tree is asked for by itself.
      [`GET ${P}/{page_id}`]: ({ path: { page_id } }) =>
        page_id === trashed.id
          ? {
              ...aPage(trashed),
              state: { state: "trashed", at: testTime("2026-12-21T08:00:00Z"), by: null },
            }
          : apiFailure("not_found"),
      ...more,
    },
  });
}

export const table = () => screen.findByRole("table", { name: "What your tokens did" });
export const line = async (text: string | RegExp) =>
  within(await table()).findByRole("row", { name: text });

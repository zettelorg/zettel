import { QueryClient } from "@tanstack/react-query";
import { vi } from "vitest";

import type { SearchFilter } from "@/api/search";
import type { SearchRequest, SearchResponse } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode } from "@/test/pages";

import { ASK_AFTER_MS, TextHits } from "./text-hits";

/** What the tests of the search in the text of pages share. */

export const SEARCH = "POST /api/workspaces/{workspace_id}/search";
export const family = testId("WorkspaceId", 1);
export const soup = aNode(1, { title: "Soup" });
export const stew = aNode(2, { title: "Stew" });
export const tagged: SearchFilter = { filter: "tag", tag_id: testId("TagId", 1) };
export const asking = (text: string, filters: SearchFilter[] = []) => ({ text, filters });

/** A page of the app that searches, and a server that answers when the test says so. */
export function setUp() {
  const waiting = new Map<string, (answer: SearchResponse) => void>();
  const sent: SearchRequest[] = [];
  const api = mockApi({
    [SEARCH]: ({ body }) => {
      sent.push(body);
      return new Promise<SearchResponse>((resolve) => {
        waiting.set(body.text, resolve);
      });
    },
  });
  const client = new QueryClient();
  const hits = new TextHits(client, family);
  const changes = vi.fn();
  hits.subscribe(changes);
  const texts = () => sent.map(({ text }) => text);
  const answer = (text: string, response: SearchResponse) => {
    waiting.get(text)?.(response);
    return vi.advanceTimersByTimeAsync(0);
  };
  const titles = () => hits.state().answer?.hits.map(({ title }) => title);
  return { api, client, hits, changes, sent, texts, answer, titles };
}
export const rest = () => vi.advanceTimersByTimeAsync(ASK_AFTER_MS);

import { QueryClient } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";

import type { SearchRequest, SearchResponse } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode } from "@/test/pages";
import { aHit, found } from "@/test/search";

import { SimilarPages } from "./similar-pages";
import { questionKey, TextHits } from "./text-hits";

const SEARCH = "POST /api/workspaces/{workspace_id}/search";
const family = testId("WorkspaceId", 1);
const soup = aNode(1, { title: "Soup" });
const asking = (text: string) => ({ text, filters: [] });

function setUp() {
  const sent: SearchRequest[] = [];
  const waiting = new Map<string, (answer: SearchResponse) => void>();
  const api = mockApi({
    [SEARCH]: ({ body }) => {
      sent.push(body);
      return new Promise<SearchResponse>((resolve) => waiting.set(body.text, resolve));
    },
  });
  const client = new QueryClient();
  const similar = new SimilarPages(client, family);
  const changes = vi.fn();
  similar.subscribe(changes);
  const answer = (text: string) =>
    waiting.get(text)?.(found([], { meaning: "ready", similar: [aHit(soup)] }));
  return { api, client, similar, changes, sent, answer };
}

it("asks once for a question, about whole words", async () => {
  const { similar, changes, sent, answer } = setUp();
  similar.ask(asking("warm meal"));
  similar.ask(asking("warm meal"));
  await vi.waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]).toMatchObject({ text: "warm meal", typing: "complete", sort: "best" });
  answer("warm meal");
  await vi.waitFor(() => expect(changes).toHaveBeenCalledOnce());
  const { question, hits, meaning } = similar.answer() ?? {};
  expect(question).toBe(questionKey(asking("warm meal")));
  expect(hits?.map(({ id }) => id)).toEqual([soup.id]);
  expect(meaning).toBe("ready");
});

it("has no answer to a question that nobody asks any more", async () => {
  const { similar, sent, answer } = setUp();
  similar.ask(asking("warm meal"));
  await vi.waitFor(() => expect(sent).toHaveLength(1));
  similar.ask(asking("cold meal"));
  await vi.waitFor(() => expect(sent).toHaveLength(2));
  answer("warm meal");
  answer("cold meal");
  await vi.waitFor(() => expect(similar.answer()).not.toBeNull());
  expect(similar.answer()?.question).toBe(questionKey(asking("cold meal")));
  similar.ask(null);
  expect(similar.answer()).toBeNull();
});

it("has its pages among those that are kept, so that one that is taken away leaves here too", async () => {
  const { client, similar, sent, answer } = setUp();
  const texts = new TextHits(client, family);
  similar.ask(asking("warm meal"));
  await vi.waitFor(() => expect(sent).toHaveLength(1));
  answer("warm meal");
  await vi.waitFor(() => expect(similar.answer()).not.toBeNull());
  expect(texts.kept()).toEqual(new Set([soup.id]));
  texts.forget();
  expect(texts.kept()).toEqual(new Set());
});

it("says nothing when it fails", async () => {
  const { api, similar, changes } = setUp();
  let failed = 0;
  api.mock({
    [SEARCH]: () => {
      failed += 1;
      return apiFailure("unavailable");
    },
  });
  similar.ask(asking("warm meal"));
  await vi.waitFor(() => expect(failed).toBe(1));
  expect(similar.answer()).toBeNull();
  expect(changes).not.toHaveBeenCalled();
});

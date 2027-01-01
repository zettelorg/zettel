import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import type { SearchRequest, SearchResponse, WorkspaceEvent } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode } from "@/test/pages";
import { aHit, found } from "@/test/search";

import { SimilarPages } from "./similar-pages";
import { ASK_AFTER_MS, questionKey, TextHits } from "./text-hits";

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

it("has no answer when it fails, and waits for none", async () => {
  const { api, similar, changes } = setUp();
  let failed = 0;
  api.mock({
    [SEARCH]: () => {
      failed += 1;
      return apiFailure("unavailable");
    },
  });
  similar.ask(asking("warm meal"));
  expect(similar.waits()).toBe(true);
  // Whoever keeps a place for it has to know.
  await vi.waitFor(() => expect(changes).toHaveBeenCalledOnce());
  expect(failed).toBe(1);
  expect(similar.answer()).toBeNull();
  expect(similar.waits()).toBe(false);
});

it("asks again when the cache is emptied while its answer is on the way", async () => {
  const { client, similar, sent, answer } = setUp();
  // As the switcher does, which asks for what it shows whenever something has changed.
  similar.subscribe(() => similar.ask(asking("warm meal")));
  similar.ask(asking("warm meal"));
  await vi.waitFor(() => expect(sent).toHaveLength(1));
  new TextHits(client, family).forget();
  await vi.waitFor(() => expect(sent).toHaveLength(2));
  answer("warm meal");
  await vi.waitFor(() => expect(similar.answer()).not.toBeNull());
  expect(sent).toHaveLength(2);
});

describe("what is shown does not outlive the right to it", () => {
  async function shown() {
    const all = setUp();
    all.similar.ask(asking("warm meal"));
    await vi.waitFor(() => expect(all.sent).toHaveLength(1));
    all.answer("warm meal");
    await vi.waitFor(() => expect(all.similar.answer()).not.toBeNull());
    return all;
  }
  const losses: WorkspaceEvent[] = [
    { type: "pages_removed", page_ids: [soup.id] },
    { type: "access_changed" },
    { type: "tree_changed" },
    { type: "spaces_changed" },
    { type: "resync" },
    { type: "ready" },
  ];

  it.each(losses)("after $type it is gone at once, and is asked for again", async (event) => {
    const { similar, changes, sent, answer } = await shown();
    changes.mockClear();
    similar.heard(event);
    expect(similar.answer()).toBeNull();
    expect(changes).toHaveBeenCalledOnce();
    similar.ask(asking("warm meal"));
    await vi.waitFor(() => expect(sent).toHaveLength(2));
    expect(similar.answer()).toBeNull();
    answer("warm meal");
    await vi.waitFor(() => expect(similar.answer()).not.toBeNull());
  });

  it("an answer that was on its way is not shown", async () => {
    const { similar, changes, sent, answer } = setUp();
    similar.ask(asking("warm meal"));
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    similar.heard({ type: "pages_removed", page_ids: [soup.id] });
    answer("warm meal");
    await vi.waitFor(() => expect(changes).toHaveBeenCalledOnce());
    similar.ask(asking("cold meal"));
    await vi.waitFor(() => expect(sent).toHaveLength(2));
    answer("cold meal");
    await vi.waitFor(() => expect(similar.answer()).not.toBeNull());
    expect(similar.answer()?.question).toBe(questionKey(asking("cold meal")));
  });

  it("is asked for once after many changes", async () => {
    const { similar, sent } = await shown();
    similar.subscribe(() => similar.ask(asking("warm meal")));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      for (let change = 0; change < 5; change += 1) {
        similar.heard({ type: "access_changed" });
        expect(similar.answer()).toBeNull();
        expect(similar.waits()).toBe(true);
        await vi.advanceTimersByTimeAsync(ASK_AFTER_MS - 1);
      }
      expect(sent).toHaveLength(1);
      await vi.advanceTimersByTimeAsync(1);
      expect(sent).toHaveLength(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("what other people do otherwise changes nothing", async () => {
    const { similar } = await shown();
    similar.heard({ type: "pages_removed", page_ids: [testId("PageId", 9)] });
    similar.heard({ type: "pages_changed", page_ids: [soup.id] });
    similar.heard({ type: "tags_changed" });
    expect(similar.answer()).not.toBeNull();
  });

  it("its pages are known for as long as they are shown", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const { client } = await shown();
      vi.advanceTimersByTime(60 * 60_000);
      expect(new TextHits(client, family).kept()).toEqual(new Set([soup.id]));
    } finally {
      vi.useRealTimers();
    }
  });
});

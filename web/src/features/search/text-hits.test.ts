import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { parseText } from "@/api/boundary";
import type { SearchFilter, SearchRequest, SearchResponse } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode } from "@/test/pages";
import { aHit, found } from "@/test/search";

import { ASK_AFTER_MS, questionKey, TextHits, worthAsking } from "./text-hits";

const SEARCH = "POST /api/workspaces/{workspace_id}/search";
const family = testId("WorkspaceId", 1);
const soup = aNode(1, { title: "Soup" });
const stew = aNode(2, { title: "Stew" });
const tagged: SearchFilter = { filter: "tag", tag_id: testId("TagId", 1) };
const asking = (text: string, filters: SearchFilter[] = []) => ({ text, filters });

/** A page of the app that searches, and a server that answers when the test says so. */
function setUp() {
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
  const titles = () => hits.state().answer?.hits.map(({ page }) => page.title);
  return { api, client, hits, changes, sent, texts, answer, titles };
}
const rest = () => vi.advanceTimersByTimeAsync(ASK_AFTER_MS);

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("what is worth a question", () => {
  it.each<[string, boolean]>([
    ["", false],
    ["s", false],
    [" s ", false],
    ["so", true],
    ["s o", true],
    ["42", true],
    ["-!", false],
    ["汤", true],
    ["か", true],
    ["국", true],
    ["é", false],
  ])("%o: %o", (text, expected) => {
    expect(worthAsking(asking(text))).toBe(expected);
  });

  it("is a filter alone, which asks for a list", () => {
    expect(worthAsking(asking("", [tagged]))).toBe(true);
  });
});

describe("asking the server for the text of pages", () => {
  it("waits a moment after the last key, and asks only for what is typed then", async () => {
    const { hits, texts, answer, titles } = setUp();
    hits.ask(asking("so"));
    await vi.advanceTimersByTimeAsync(ASK_AFTER_MS - 1);
    hits.ask(asking("sou"));
    await vi.advanceTimersByTimeAsync(ASK_AFTER_MS - 1);
    expect(texts()).toEqual([]);
    expect(hits.state()).toMatchObject({ status: "waiting", answer: null });
    await vi.advanceTimersByTimeAsync(1);
    expect(texts()).toEqual(["sou"]);
    await answer("sou", found([aHit(soup)]));
    expect(hits.state().status).toBe("answered");
    expect(hits.state().answer?.question).toBe(questionKey(asking("sou")));
    expect(titles()).toEqual(["Soup"]);
  });

  it("sends the text as typed, the filters, and by what to order", async () => {
    const { hits, sent } = setUp();
    hits.ask(asking("soup ", [tagged]));
    await rest();
    hits.ask(asking("", [tagged]));
    await rest();
    expect(sent).toEqual([
      { text: "soup ", typing: "in_progress", filters: [tagged], sort: "best", after: null },
      { text: "", typing: "in_progress", filters: [tagged], sort: "edited_newest", after: null },
    ]);
  });

  it("asks nothing for one letter, and forgets what it had", async () => {
    const { hits, texts, answer } = setUp();
    hits.ask(asking("so"));
    await rest();
    await answer("so", found([aHit(soup)]));
    hits.ask(asking("s"));
    await rest();
    hits.ask(null);
    await rest();
    expect(texts()).toEqual(["so"]);
    expect(hits.state()).toMatchObject({ status: "idle", answer: null });
  });

  it("keeps the rows of the question before until the new ones are there", async () => {
    const { hits, answer, titles } = setUp();
    hits.ask(asking("so"));
    await rest();
    await answer("so", found([aHit(soup)]));
    hits.ask(asking("st"));
    await rest();
    // Still the old answer, and it says which question it is the answer to.
    expect(hits.state().status).toBe("waiting");
    expect(titles()).toEqual(["Soup"]);
    expect(hits.state().answer?.question).toBe(questionKey(asking("so")));
    await answer("st", found([aHit(stew)]));
    expect(titles()).toEqual(["Stew"]);
  });

  it("drops an answer that comes after a later question was asked", async () => {
    const { hits, answer, titles, changes } = setUp();
    hits.ask(asking("so"));
    await rest();
    hits.ask(asking("st"));
    await rest();
    // The question that was taken back has not failed: nobody waits for it any more.
    expect(hits.state()).toMatchObject({ status: "waiting", failure: null });
    await answer("st", found([aHit(stew)]));
    changes.mockClear();
    // The answer to the first question arrives last.
    await answer("so", found([aHit(soup)]));
    expect(titles()).toEqual(["Stew"]);
    expect(changes).not.toHaveBeenCalled();
  });

  it("asks nothing while an input method puts a word together, and then for the word", async () => {
    const { hits, texts } = setUp();
    hits.composing(true);
    hits.ask(asking("ta"));
    await rest();
    hits.ask(asking("tang"));
    await rest();
    expect(texts()).toEqual([]);
    hits.ask(asking("汤"));
    hits.composing(false);
    await rest();
    expect(texts()).toEqual(["汤"]);
  });

  it("says so when the server cannot answer, and asks again with the next key", async () => {
    const { hits, api, answer, titles } = setUp();
    api.mock({ [SEARCH]: () => apiFailure("unavailable") });
    hits.ask(asking("so"));
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    expect(hits.state()).toMatchObject({ status: "failed", failure: "refused", answer: null });

    // Too much matches: that is about what was typed, and not about the server.
    api.mock({ [SEARCH]: () => apiFailure("search_too_broad") });
    hits.ask(asking("so a"));
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    expect(hits.state()).toMatchObject({ status: "failed", failure: "too_broad", answer: null });

    api.mock({ [SEARCH]: () => Promise.reject(new TypeError("Failed to fetch")) });
    hits.ask(asking("sou"));
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    expect(hits.state()).toMatchObject({ status: "failed", failure: "unreachable" });

    api.mock({ [SEARCH]: () => found([aHit(soup)]) });
    hits.ask(asking("soup"));
    await rest();
    await answer("soup", found([]));
    expect(titles()).toEqual(["Soup"]);
  });

  it("answers at once what it was asked a moment ago", async () => {
    const { hits, texts, answer, titles } = setUp();
    hits.ask(asking("so"));
    await rest();
    await answer("so", found([aHit(soup)]));
    hits.ask(asking("sou"));
    hits.ask(asking("so"));
    expect(hits.state().status).toBe("answered");
    expect(titles()).toEqual(["Soup"]);
    await rest();
    expect(texts()).toEqual(["so"]);
  });

  it("forgets its answers when told to, and asks again for the same text", async () => {
    const { hits, texts, answer } = setUp();
    hits.ask(asking("so"));
    await rest();
    await answer("so", found([aHit(soup)]));
    hits.ask(null);
    hits.forget();
    hits.ask(asking("so"));
    expect(hits.state().status).toBe("waiting");
    await rest();
    expect(texts()).toEqual(["so", "so"]);
  });

  it("knows the pages of every answer it keeps, on screen or not", async () => {
    const { hits, answer } = setUp();
    hits.ask(asking("so"));
    await rest();
    await answer("so", found([aHit(soup)]));
    hits.ask(asking("st"));
    await rest();
    await answer("st", found([aHit(stew)]));
    expect([...hits.kept()].sort()).toEqual([soup.id, stew.id].sort());
    hits.forget();
    expect([...hits.kept()]).toEqual([stew.id]);
  });

  it("takes back the request that nobody waits for any more", async () => {
    const { hits, api, client } = setUp();
    api.mock({ [SEARCH]: () => new Promise<SearchResponse>(() => undefined) });
    hits.ask(asking("so"));
    await rest();
    const first = client.getQueryCache().getAll()[0];
    expect(first?.state.fetchStatus).toBe("fetching");
    hits.ask(asking("sou"));
    await vi.advanceTimersByTimeAsync(0);
    // The first request is given up as soon as the next key comes, not when its answer does.
    expect(first?.state.fetchStatus).toBe("idle");
    expect(first?.state.data).toBeUndefined();
  });

  it("sends no more filters than the server takes", async () => {
    const { hits, sent } = setUp();
    const many = Array.from({ length: 25 }, (_, days): SearchFilter => ({
      filter: "edited",
      within: { range: "last_days", days },
    }));
    hits.ask(asking("so", many));
    await rest();
    expect(sent[0]?.filters).toHaveLength(20);
  });

  it("keeps no answer from an index that was still being built", async () => {
    const { hits, texts, answer } = setUp();
    hits.ask(asking("so"));
    await rest();
    await answer("so", found([aHit(soup)], { index: { index: "building", percent: 40 } }));
    hits.ask(asking("sou"));
    hits.ask(asking("so"));
    // Asked again: by now the server may have read the rest.
    expect(hits.state().status).toBe("waiting");
    await rest();
    expect(texts()).toEqual(["so", "so"]);
    await answer("so", found([aHit(soup), aHit(stew)]));
    expect(hits.state().answer?.index).toEqual({ index: "ready" });
  });

  it("asks nothing any more once it is closed", async () => {
    const { hits, texts } = setUp();
    hits.ask(asking("so"));
    hits.close();
    await rest();
    expect(texts()).toEqual([]);
    expect(hits.state().status).toBe("idle");
  });
});

describe("the next part of an answer", () => {
  const next = parseText("SearchCursor", "more");

  it("is put below what is there, and no page is listed twice", async () => {
    const { hits, api, titles } = setUp();
    const asked: (string | null)[] = [];
    const parts = [
      found([aHit(soup)], { next: null }),
      found([aHit(soup), aHit(stew)], { next: null }),
    ];
    api.mock({
      [SEARCH]: ({ body }) => {
        asked.push(body.after);
        const part = body.after === null ? parts[0] : parts[1];
        return { ...(part ?? found([])), next: body.after === null ? next : null };
      },
    });
    expect(next).not.toBeNull();
    hits.ask(asking("so"));
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    expect(hits.state().answer?.next).toBe("more");
    const more = hits.more();
    expect(hits.state().more).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    await more;
    expect(titles()).toEqual(["Soup", "Stew"]);
    expect(hits.state()).toMatchObject({ status: "answered", more: false, moreFailed: false });
    expect(hits.state().answer?.next).toBeNull();
    expect(asked).toEqual([null, "more"]);
  });

  it("says so when the next part does not come, and keeps what is listed", async () => {
    const { hits, api, titles } = setUp();
    api.mock({
      [SEARCH]: ({ body }) =>
        body.after === null ? found([aHit(soup)], { next }) : apiFailure("unavailable"),
    });
    hits.ask(asking("so"));
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    await hits.more();
    expect(hits.state()).toMatchObject({ status: "answered", more: false, moreFailed: true });
    expect(titles()).toEqual(["Soup"]);
    expect(hits.state().answer?.next).toBe("more");
  });
});

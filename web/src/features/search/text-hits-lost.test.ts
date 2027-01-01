import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { parseText } from "@/api/boundary";
import type { PageId, WorkspaceEvent } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { aNode } from "@/test/pages";
import { aHit, found } from "@/test/search";

import { asking, rest, SEARCH, setUp, soup, stew } from "./text-hits-testing";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("what is shown does not outlive the right to it", () => {
  const pie = aNode(3, { title: "Pie" });
  const bread = aNode(4, { title: "Bread" });
  const anyPage: WorkspaceEvent[] = [
    { type: "access_changed" },
    { type: "tree_changed" },
    { type: "spaces_changed" },
    { type: "resync" },
    { type: "ready" },
  ];
  const removed = (...pages: { id: PageId }[]): WorkspaceEvent => ({
    type: "pages_removed",
    page_ids: pages.map(({ id }) => id),
  });

  async function shown() {
    const all = setUp();
    all.hits.ask(asking("so"));
    await rest();
    await all.answer("so", found([aHit(soup), aHit(stew), aHit(pie)]));
    return all;
  }

  it("a page that is taken away is gone at once, and the others stay", async () => {
    const { hits, titles, texts } = await shown();
    hits.heard(removed(stew));
    expect(hits.state().status).toBe("answered");
    expect(titles()).toEqual(["Soup", "Pie"]);
    await rest();
    expect(texts()).toEqual(["so"]);
    // Nor is it there for whoever types the same again.
    hits.ask(asking("sou"));
    hits.ask(asking("so"));
    expect(hits.state().status).toBe("waiting");
    expect(titles()).toEqual(["Soup", "Pie"]);
  });

  it.each(anyPage)("after $type it asks once more, and only what is gone moves", async (event) => {
    const { hits, titles, texts, answer } = await shown();
    hits.heard(event);
    hits.heard(event);
    // The rows hold their places, and can be chosen, until the answer is there.
    expect(hits.state().status).toBe("answered");
    expect(titles()).toEqual(["Soup", "Stew", "Pie"]);
    await rest();
    expect(texts()).toEqual(["so", "so"]);
    await answer("so", found([aHit(bread), aHit(pie), aHit(soup)]));
    expect(titles()).toEqual(["Soup", "Pie", "Bread"]);
    await rest();
    expect(texts()).toHaveLength(2);
  });

  it("nothing is shown if nobody can say what may be", async () => {
    const { hits, api, titles } = await shown();
    hits.heard({ type: "access_changed" });
    api.mock({ [SEARCH]: () => apiFailure("unavailable") });
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    expect(titles()).toBeUndefined();
    expect(hits.state()).toMatchObject({ status: "failed", failure: "refused" });
  });

  it("an answer that was on its way is asked for anew", async () => {
    const { hits, titles, texts, answer } = setUp();
    hits.ask(asking("so"));
    await rest();
    hits.heard(removed(stew));
    await answer("so", found([aHit(soup), aHit(stew)]));
    expect(titles()).toBeUndefined();
    await rest();
    expect(texts()).toEqual(["so", "so"]);
    await answer("so", found([aHit(soup)]));
    expect(titles()).toEqual(["Soup"]);
  });

  it("what changes while it is asked for once more is asked for after that", async () => {
    const { hits, titles, texts, answer } = await shown();
    hits.heard({ type: "access_changed" });
    await rest();
    hits.heard({ type: "access_changed" });
    await answer("so", found([aHit(soup), aHit(stew)]));
    expect(titles()).toEqual(["Soup", "Stew"]);
    await rest();
    expect(texts()).toHaveLength(3);
    await answer("so", found([aHit(soup)]));
    expect(titles()).toEqual(["Soup"]);
  });

  it("asks for as many as are listed", async () => {
    const { hits, api, titles } = setUp();
    const next = parseText("SearchCursor", "more");
    api.mock({
      [SEARCH]: ({ body }) =>
        body.after === undefined
          ? found([aHit(soup)], { next })
          : found([aHit(stew)], { next: null }),
    });
    hits.ask(asking("so"));
    await rest();
    await hits.more();
    expect(titles()).toEqual(["Soup", "Stew"]);
    hits.heard({ type: "access_changed" });
    await rest();
    await vi.advanceTimersByTimeAsync(0);
    expect(titles()).toEqual(["Soup", "Stew"]);
    expect(api.calls(SEARCH)).toHaveLength(4);
  });

  it("what other people do otherwise changes nothing", async () => {
    const { hits, texts } = await shown();
    hits.heard({ type: "pages_changed", page_ids: [soup.id] });
    hits.heard({ type: "tags_changed" });
    await rest();
    expect(texts()).toEqual(["so"]);
  });
});

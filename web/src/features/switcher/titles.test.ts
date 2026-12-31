import { describe, expect, it } from "vitest";

import type { PageId } from "@/api/types";
import { buildTree } from "@/features/tree";
import { TitleSearch, type FromWorker, type ToWorker } from "@/lib/title-index";
import { testTime } from "@/test/ids";
import { aChild, aNode } from "@/test/pages";

import { titleChanges, titled, Titles } from "./titles";

describe("what the index of titles is told about a change of the tree", () => {
  const before = buildTree([aNode(1), aNode(2), aNode(3)]);

  it("a new title, a new time of the last edit, and a new page", () => {
    const renamed = aNode(1, { title: "Budget" });
    const edited = aNode(2, { updated_at: testTime("2026-12-24T09:00:00Z") });
    const after = buildTree([renamed, edited, aNode(3), aNode(4)]);
    expect(titleChanges(before, after)).toEqual({
      changed: [renamed, edited, aNode(4)],
      removed: [],
    });
  });

  it("a page that is gone", () => {
    expect(titleChanges(before, buildTree([aNode(1), aNode(3)]))).toEqual({
      changed: [],
      removed: [aNode(2).id],
    });
  });

  it("a page that was put into another one: what is above a page decides between equal ones", () => {
    const moved = aChild(2, 1);
    const after = buildTree([aNode(1), moved, aNode(3)]);
    expect(titleChanges(before, after)).toEqual({ changed: [moved], removed: [] });
  });

  it("another name for a page, and one that was taken away", () => {
    const named = aNode(2, { other_names: ["Vacation"] });
    expect(titleChanges(before, buildTree([aNode(1), named, aNode(3)]))).toEqual({
      changed: [named],
      removed: [],
    });
    expect(titled(named).names).toEqual(["Vacation"]);
  });

  it("nothing about a page that only got an icon, or another place among its siblings", () => {
    const after = buildTree([aNode(1), aNode(2, { icon: "🌱" }), aNode(3, { sort_key: null })]);
    expect(titleChanges(before, after)).toEqual({ changed: [], removed: [] });
  });

  it("calls a page without a title Untitled, and names the page it is in", () => {
    expect(titled(aChild(2, 1, { title: "" }))).toEqual({
      id: aNode(2).id,
      title: "Untitled",
      updated_at: aNode(2).updated_at,
      above: aNode(1).id,
      names: [],
    });
    expect(titled(aNode(1)).above).toBeNull();
  });
});

describe("the index of titles, when its worker breaks", () => {
  /** Workers the test can break, each with what it was sent. */
  function workers() {
    const made: { sent: ToWorker<PageId>[]; say: (message: FromWorker<PageId>) => void }[] = [];
    const open = () =>
      new TitleSearch<PageId>(() => {
        const worker: (typeof made)[number] = { sent: [], say: () => undefined };
        made.push(worker);
        return {
          post: (message) => worker.sent.push(message),
          listen: (on) => {
            worker.say = on;
          },
          close: () => undefined,
        };
      });
    return { made, open };
  }
  const kinds = (worker: { sent: ToWorker<PageId>[] } | undefined) =>
    worker?.sent.map(({ type }) => type);

  it("starts another one, once, and gives it the titles and the question again", () => {
    const { made, open } = workers();
    const titles = new Titles(open);
    titles.start();
    titles.setTree(buildTree([aNode(1), aNode(2)]));
    made[0]?.say({ type: "loaded", titles: 2 });
    titles.ask("page");
    expect(titles.state().status).toBe("ready");

    made[0]?.say({ type: "failed" });
    expect(made).toHaveLength(2);
    expect(kinds(made[1])).toEqual(["personal", "replace", "query"]);
    // Until the new one has the titles, it is reading them, not broken.
    expect(titles.state().status).toBe("loading");
    made[1]?.say({ type: "loaded", titles: 2 });
    expect(titles.state().status).toBe("ready");
  });

  it("forgets what it found among the titles of before when it is given all titles anew", async () => {
    const { made, open } = workers();
    const titles = new Titles(open);
    titles.start();
    // Asked before any title was there, as by somebody who typed at once: nothing is found.
    titles.ask("page");
    made[0]?.say({ type: "hits", number: 1, hits: [] });
    expect(titles.state().answer).toEqual({ text: "page", hits: [] });
    titles.setTree(buildTree([aNode(1), aNode(2)]));
    expect(titles.state().answer).toBeNull();
    made[0]?.say({ type: "loaded", titles: 2 });
    // Ready, and still without an answer until the question was asked of the new titles.
    expect(titles.state()).toMatchObject({ status: "ready", answer: null });
    await Promise.resolve();
    expect(kinds(made[0])).toEqual(["personal", "query", "replace", "query"]);
  });

  it("stays off when the second one breaks too", () => {
    const { made, open } = workers();
    const titles = new Titles(open);
    titles.start();
    titles.setTree(buildTree([aNode(1)]));
    made[0]?.say({ type: "failed" });
    made[1]?.say({ type: "failed" });
    expect(made).toHaveLength(2);
    expect(titles.state().status).toBe("unavailable");
  });

  it("tries once more where no worker starts at all", () => {
    let tries = 0;
    const titles = new Titles(
      () =>
        new TitleSearch<PageId>(() => {
          tries += 1;
          throw new Error("no workers here");
        }),
    );
    titles.start();
    expect(tries).toBe(2);
    expect(titles.state().status).toBe("unavailable");
  });

  it("tells whoever watches", () => {
    const { made, open } = workers();
    const titles = new Titles(open);
    let heard = 0;
    titles.subscribe(() => (heard += 1));
    titles.start();
    const before = heard;
    made[0]?.say({ type: "failed" });
    expect(heard).toBeGreaterThan(before);
  });
});

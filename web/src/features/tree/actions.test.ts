import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Page, PageNode, ParentRef } from "@/api/types";
import { AnswerLost } from "@/api/outcome";
import { PATIENCE } from "@/lib/patience";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { pageInTrash, whereIs } from "@/test/pages";

import { treeActions, type MoveQuestion, type TreeActions } from "./actions";
import { TreeStore } from "./store";
import { aChild, aNode, aPart, inPage, inSpace, manualSource, settled } from "./testing";

const workspace = testId("WorkspaceId", 1);
const page = (n: number) => testId("PageId", n);
const space1: ParentRef = { in: "space", space_id: testId("SpaceId", 1) };
const below = (n: number): ParentRef => ({ in: "page", page_id: page(n) });
const P = "/api/workspaces/{workspace_id}/pages";

function aPage(node: PageNode): Page {
  return {
    ...node,
    state: { state: "live" },
    created_by: null,
    created_at: testTime("2026-12-01T09:00:00Z"),
    ...whereIs(node),
  };
}

/** A request the test answers when it likes. */
function held<Answer>() {
  let release: (answer: Answer) => void = () => undefined;
  const promise = new Promise<Answer>((resolve) => (release = resolve));
  return { promise, release };
}

let store: TreeStore;
let actions: TreeActions;
const opened = vi.fn<(node: PageNode) => void>();
const ask = vi.fn<(question: MoveQuestion) => void>();
const refused = vi.fn<(error: unknown) => void>();
const lost = vi.fn<() => void>();

const titles = (n = 0) =>
  store
    .view()
    .tree.childrenOf(n === 0 ? inSpace(1) : inPage(n))
    .map(({ title }) => title);

// Space 1: pages 1, 2, 3. Below 1: 4.
beforeEach(async () => {
  vi.clearAllMocks();
  const server = manualSource();
  store = new TreeStore(
    server.source,
    {
      gone: () => undefined,
      saved: () => undefined,
      spaces: () => undefined,
      appeared: () => undefined,
    },
    () => undefined,
  );
  store.reload();
  await server.parts[0]?.answer(aPart([aNode(1), aNode(2), aNode(3), aChild(4, 1)]));
  const client = new QueryClient();
  actions = treeActions({ client, workspace, store, opened, ask, refused, lost });
});

describe("create", () => {
  it("shows the page at once, sends it, and opens the page the server made", async () => {
    const answer = held<Page>();
    const api = mockApi({ [`POST ${P}`]: () => answer.promise });
    const made = actions.create.mutateAsync({ parent: below(1), order: { to: "first" } });
    await settled();

    expect(titles(1)).toEqual(["", "Page 4"]);
    expect([...store.view().pending.values()]).toEqual(["create"]);
    expect(api.calls(`POST ${P}`)[0]?.body).toEqual({
      parent_page_id: page(1),
      position: "first",
      title: "",
    });
    expect(opened).not.toHaveBeenCalled();

    const node = aChild(9, 1, { title: "", sort_key: aChild(0, 1).sort_key });
    answer.release(aPage(node));
    await expect(made).resolves.toEqual(aPage(node));
    expect(
      store
        .view()
        .tree.childrenOf(inPage(1))
        .map(({ id }) => id),
    ).toEqual([page(9), page(4)]);
    expect(store.view().pending.size).toBe(0);
    expect(opened).toHaveBeenCalledExactlyOnceWith(aPage(node));
  });

  it("takes the placeholder away when the server refuses, and opens nothing", async () => {
    mockApi({ [`POST ${P}`]: () => apiFailure("forbidden") });
    await expect(
      actions.create.mutateAsync({ parent: space1, order: { to: "last" } }),
    ).rejects.toThrow();
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(opened).not.toHaveBeenCalled();
  });
});

describe("rename and icon", () => {
  it.each([
    {
      name: "a new title",
      run: () => actions.rename.mutateAsync({ page: page(2), title: "Two", known: ["Page 2"] }),
      body: { title: "Two", expected_titles: ["Page 2"] },
      answer: aNode(2, { title: "Two" }),
    },
    {
      name: "a new icon",
      run: () => actions.setIcon.mutateAsync({ page: page(2), icon: "🌱" }),
      body: { icon: "🌱" },
      answer: aNode(2, { icon: "🌱" }),
    },
    {
      name: "no icon",
      run: () => actions.clearIcon.mutateAsync({ page: page(2) }),
      body: { icon: "" },
      answer: aNode(2),
    },
  ])("sends $name and shows it at once", async ({ run, body, answer }) => {
    const reply = held<Page>();
    const api = mockApi({ [`PATCH ${P}/{page_id}`]: () => reply.promise });
    const done = run();
    await settled();
    expect(store.view().tree.byId.get(page(2))).toMatchObject({
      title: answer.title,
      icon: answer.icon,
    });
    expect(api.calls(`PATCH ${P}/{page_id}`)[0]).toMatchObject({
      path: { workspace_id: workspace, page_id: page(2) },
      body,
    });
    reply.release(aPage(answer));
    await done;
    expect(store.view().ops).toEqual([]);
    expect(store.view().tree.byId.get(page(2))).toEqual(answer);
  });

  it("shows the old title again when the server refuses", async () => {
    mockApi({ [`PATCH ${P}/{page_id}`]: () => apiFailure("forbidden") });
    actions.rename.mutate({ page: page(2), title: "Two", known: ["Page 2"] });
    expect(titles()).toEqual(["Page 1", "Two", "Page 3"]);
    await settled();
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
  });

  it("sends the changes to one page one after the other, and those to others at the same time", async () => {
    const replies = [held<Page>(), held<Page>(), held<Page>()];
    const api = mockApi({
      [`PATCH ${P}/{page_id}`]: () =>
        replies[api.calls(`PATCH ${P}/{page_id}`).length - 1]?.promise ?? aPage(aNode(1)),
    });
    actions.rename.mutate({ page: page(2), title: "T", known: ["Page 2"] });
    actions.rename.mutate({ page: page(2), title: "Tw", known: ["Page 2", "T"] });
    actions.rename.mutate({ page: page(3), title: "Three", known: ["Page 3"] });
    await settled();
    expect(titles()).toEqual(["Page 1", "Tw", "Three"]);
    expect(api.calls(`PATCH ${P}/{page_id}`).map(({ body }) => body)).toEqual([
      { title: "T", expected_titles: ["Page 2"] },
      { title: "Three", expected_titles: ["Page 3"] },
    ]);

    replies[0]?.release(aPage(aNode(2, { title: "T" })));
    await settled();
    expect(api.calls(`PATCH ${P}/{page_id}`)[2]?.body).toEqual({
      title: "Tw",
      expected_titles: ["Page 2", "T"],
    });
    expect(titles()).toEqual(["Page 1", "Tw", "Three"]);
  });
});

describe("move", () => {
  const move = {
    page: page(3),
    parent: below(1),
    order: { to: "after", page_id: page(4) },
  } as const;

  it("shows the page in its new place at once, marked as on its way, and asks before access changes", async () => {
    const reply = held<Page>();
    const api = mockApi({ [`POST ${P}/{page_id}/move`]: () => reply.promise });
    const done = actions.move.mutateAsync(move);
    await settled();
    expect(titles()).toEqual(["Page 1", "Page 2"]);
    expect(titles(1)).toEqual(["Page 4", "Page 3"]);
    expect(store.view().pending.get(page(3))).toBe("move");
    expect(api.calls(`POST ${P}/{page_id}/move`)[0]).toMatchObject({
      path: { page_id: page(3) },
      body: { after_page_id: page(4), access_change: "ask" },
    });

    reply.release(aPage(aChild(3, 1, { sort_key: aChild(5, 1).sort_key })));
    await done;
    expect(titles(1)).toEqual(["Page 4", "Page 3"]);
    expect(store.view().pending.size).toBe(0);
  });

  it("puts the page back when the server refuses, and says why when nothing else does", async () => {
    mockApi({ [`POST ${P}/{page_id}/move`]: () => apiFailure("bad_request") });
    await expect(actions.move.mutateAsync(move)).rejects.toThrow();
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(titles(1)).toEqual(["Page 4"]);
    expect(refused).toHaveBeenCalledOnce();
    expect(ask).not.toHaveBeenCalled();
  });

  it("puts the page back and asks the person when the move would change who can open it", async () => {
    const api = mockApi({ [`POST ${P}/{page_id}/move`]: () => apiFailure("access_would_change") });
    await expect(actions.move.mutateAsync(move)).rejects.toThrow();
    expect(titles(1)).toEqual(["Page 4"]);
    const question: MoveQuestion = {
      moves: [move],
      batch: [move.page],
      about: "access_change",
      agreed: { access_change: "ask", public: "ask" },
    };
    expect(ask).toHaveBeenCalledExactlyOnceWith(question);
    expect(refused).not.toHaveBeenCalled();

    api.mock({
      [`POST ${P}/{page_id}/move`]: () => aPage(aChild(3, 1, { sort_key: aChild(5, 1).sort_key })),
    });
    await actions.accept(question);
    expect(api.calls(`POST ${P}/{page_id}/move`)[1]).toMatchObject({
      query: { public: "ask" },
      body: { access_change: "accept" },
    });
    expect(titles(1)).toEqual(["Page 4", "Page 3"]);
  });

  it("moves the page nowhere if the one beside it has gone somewhere else before the yes", async () => {
    const api = mockApi({ [`POST ${P}/{page_id}/move`]: () => apiFailure("access_would_change") });
    await expect(actions.move.mutateAsync(move)).rejects.toThrow();
    const [question] = ask.mock.calls[0] ?? [];
    if (question === undefined) throw new Error("nobody was asked");
    api.mock({ [`POST ${P}/{page_id}/move`]: () => apiFailure("bad_request") });
    await expect(actions.accept(question)).rejects.toThrow();
    // The yes was for this parent, and the server is told so.
    expect(api.calls(`POST ${P}/{page_id}/move`)[1]?.body).toEqual({
      parent_page_id: page(1),
      after_page_id: page(4),
      access_change: "accept",
    });
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(refused).toHaveBeenCalledOnce();
  });

  it("asks before a move puts the page where a public link shows it, and moves nothing until then", async () => {
    const api = mockApi({ [`POST ${P}/{page_id}/move`]: () => apiFailure("would_be_public") });
    await expect(actions.move.mutateAsync(move)).rejects.toThrow();
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
    const question: MoveQuestion = {
      moves: [move],
      batch: [move.page],
      about: "public",
      agreed: { access_change: "ask", public: "ask" },
    };
    expect(ask).toHaveBeenCalledExactlyOnceWith(question);
    expect(refused).not.toHaveBeenCalled();

    api.mock({
      [`POST ${P}/{page_id}/move`]: () => aPage(aChild(3, 1, { sort_key: aChild(5, 1).sort_key })),
    });
    await actions.accept(question);
    expect(api.calls(`POST ${P}/{page_id}/move`)[1]).toMatchObject({
      query: { public: "accept" },
      body: { access_change: "ask" },
    });
    expect(titles(1)).toEqual(["Page 4", "Page 3"]);
  });

  it("keeps the first yes when the server asks the second question", async () => {
    const api = mockApi({ [`POST ${P}/{page_id}/move`]: () => apiFailure("would_be_public") });
    const first: MoveQuestion = {
      moves: [move],
      batch: [move.page],
      about: "access_change",
      agreed: { access_change: "ask", public: "ask" },
    };
    await expect(actions.accept(first)).rejects.toThrow();
    const second: MoveQuestion = {
      moves: [move],
      batch: [move.page],
      about: "public",
      agreed: { access_change: "accept", public: "ask" },
    };
    expect(ask).toHaveBeenCalledExactlyOnceWith(second);

    api.mock({
      [`POST ${P}/{page_id}/move`]: () => aPage(aChild(3, 1, { sort_key: aChild(5, 1).sort_key })),
    });
    await actions.accept(second);
    expect(api.calls(`POST ${P}/{page_id}/move`)[1]).toMatchObject({
      query: { public: "accept" },
      body: { access_change: "accept" },
    });
  });

  it("sends the moves of a workspace one after the other, and shows them all at once", async () => {
    const first = held<Page>();
    const api = mockApi({ [`POST ${P}/{page_id}/move`]: () => first.promise });
    actions.move.mutate(move);
    actions.move.mutate({ page: page(2), parent: below(3), order: { to: "last" } });
    await settled();
    expect(titles()).toEqual(["Page 1"]);
    expect(titles(3)).toEqual(["Page 2"]);
    expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(1);

    api.mock({ [`POST ${P}/{page_id}/move`]: () => aPage(aChild(2, 3)) });
    first.release(aPage(aChild(3, 1, { sort_key: aChild(5, 1).sort_key })));
    await vi.waitFor(() => expect(store.view().ops).toEqual([]));
    expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(2);
    expect(titles(3)).toEqual(["Page 2"]);
  });
});

describe("trash and duplicate", () => {
  it("keeps a page in the tree, marked, until the server has moved it to the trash with what is below", async () => {
    const reply = held<Page>();
    const api = mockApi({ [`POST ${P}/{page_id}/trash`]: () => reply.promise });
    const done = actions.trash.mutateAsync({ page: page(1) });
    await settled();
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(store.view().pending.get(page(1))).toBe("trash");
    expect(api.calls(`POST ${P}/{page_id}/trash`)[0]?.path).toEqual({
      workspace_id: workspace,
      page_id: page(1),
    });

    reply.release(pageInTrash(page(1)));
    await done;
    expect(titles()).toEqual(["Page 2", "Page 3"]);
    expect(store.view().tree.byId.has(page(4))).toBe(false);
  });

  it("shows a copy once the server has made it", async () => {
    const copy = aNode(8, { title: "Page 2 (copy)" });
    const api = mockApi({
      [`POST ${P}/{page_id}/duplicate`]: () => ({ ...aPage(copy), skipped_restricted: 2 }),
    });
    const made = await actions.duplicate.mutateAsync({ page: page(2), subpages: "all" });
    expect(api.calls(`POST ${P}/{page_id}/duplicate`)[0]?.body).toEqual({ subpages: "all" });
    expect(made.skipped_restricted).toBe(2);
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3", "Page 2 (copy)"]);
  });
});

describe("a change whose answer never comes", () => {
  it("is given up after a while, as a change that may have been made: the tree is read again", async () => {
    vi.useFakeTimers();
    try {
      const api = mockApi({
        [`PATCH ${P}/{page_id}`]: () => new Promise<Page>(() => undefined),
        "GET /api/workspaces/{workspace_id}/tree": () => aPart([aNode(2, { title: "Two" })]),
        "GET /api/workspaces/{workspace_id}/spaces": () => listOf([]),
      });
      const sent = actions.rename.mutateAsync({ page: page(2), title: "Two", known: ["Page 2"] });
      const outcome = expect(sent).rejects.toBeInstanceOf(AnswerLost);
      await vi.advanceTimersByTimeAsync(PATIENCE - 1);
      expect(store.view().ops).toHaveLength(1);
      await vi.advanceTimersByTimeAsync(1);
      await outcome;

      expect(store.view().ops).toEqual([]);
      expect(lost).toHaveBeenCalledOnce();
      expect(refused).not.toHaveBeenCalled();
      expect(api.calls(`PATCH ${P}/{page_id}`)).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("is not called refused when the server could not be reached, or failed inside", async () => {
    mockApi({ [`POST ${P}/{page_id}/trash`]: () => apiFailure("internal") });
    await expect(actions.trash.mutateAsync({ page: page(2) })).rejects.toThrow();
    expect(lost).toHaveBeenCalledOnce();
    expect(refused).not.toHaveBeenCalled();
    expect(store.view().pending.size).toBe(0);
  });

  it("says a refusal as one, whatever kind it is", async () => {
    mockApi({ [`POST ${P}/{page_id}/trash`]: () => apiFailure("forbidden") });
    await expect(actions.trash.mutateAsync({ page: page(2) })).rejects.toThrow();
    expect(refused).toHaveBeenCalledOnce();
    expect(lost).not.toHaveBeenCalled();
  });
});

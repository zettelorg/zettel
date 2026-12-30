import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { limits } from "@/api/limits";
import type { PageId, ParentRef } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";

import { treeActions, type MoveInput, type MoveQuestion, type TreeActions } from "./actions";
import { TreeStore } from "./store";
import { aNode, aPart, manualSource } from "./testing";
import { aPage, P, W } from "./view-testing";
import { inPage, pagesInTrash } from "@/test/pages";

const workspace = testId("WorkspaceId", 1);
const page = (n: number) => testId("PageId", n);
const target: ParentRef = { in: "page", page_id: page(1) };
const into = (n: number): MoveInput => ({ page: page(n), parent: target, order: { to: "last" } });

let store: TreeStore;
let actions: TreeActions;
const ask = vi.fn<(question: MoveQuestion) => void>();
const refused = vi.fn<(error: unknown) => void>();

/** Space 1 with the pages from 1 to `count`. */
async function start(count: number) {
  const server = manualSource();
  const ignore = () => undefined;
  const hooks = { gone: ignore, saved: ignore, spaces: ignore, appeared: ignore };
  store = new TreeStore(server.source, hooks, ignore);
  store.reload();
  const pages = Array.from({ length: count }, (_, at) => aNode(at + 1));
  await server.parts[0]?.answer(aPart(pages));
  const client = new QueryClient();
  const context = { client, workspace, store, opened: ignore, ask, refused, lost: ignore };
  actions = treeActions(context);
}

const left = () => store.view().tree.byId.size;

beforeEach(() => {
  vi.clearAllMocks();
});

describe("several pages that are moved together", () => {
  it("are asked about once, by what is asked, and those that need no yes are moved", async () => {
    await start(5);
    const asks = new Map<PageId, "access_would_change" | "would_be_public">([
      [page(2), "access_would_change"],
      [page(3), "access_would_change"],
      [page(4), "would_be_public"],
    ]);
    const api = mockApi({
      [`POST ${P}/{page_id}/move`]: ({ path }) => {
        const code = asks.get(path.page_id);
        return code === undefined ? aPage(aNode(5)) : apiFailure(code);
      },
    });
    await expect(actions.moveAll.mutateAsync([2, 3, 4, 5].map(into))).rejects.toThrow();
    expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(4);
    const agreed = { access_change: "ask", public: "ask" };
    const batch = [2, 3, 4, 5].map(page);
    expect(ask.mock.calls).toEqual([
      [{ moves: [into(2), into(3)], batch, about: "access_change", agreed }],
      [{ moves: [into(4)], batch, about: "public", agreed }],
    ]);
    expect(refused).not.toHaveBeenCalled();
  });

  it("stand in the order they had, also when one of them had to wait for a yes", async () => {
    await start(4);
    const landed = (id: PageId) => aPage({ ...aNode(9), id, ...inPage(page(1)) });
    const api = mockApi({
      [`POST ${P}/{page_id}/move`]: ({ path, body }) =>
        path.page_id === page(3) && body.access_change === "ask"
          ? apiFailure("access_would_change")
          : landed(path.page_id),
    });
    await expect(actions.moveAll.mutateAsync([2, 3, 4].map(into))).rejects.toThrow();
    const [question] = ask.mock.calls[0] ?? [];
    if (question === undefined) throw new Error("nobody was asked");
    await actions.accept(question);
    expect(api.calls(`POST ${P}/{page_id}/move`).at(-1)).toMatchObject({
      path: { page_id: page(3) },
      body: { after_page_id: page(2), access_change: "accept" },
    });
  });

  it("are said to be refused once, however many of them were for the same reason", async () => {
    await start(4);
    mockApi({
      [`POST ${P}/{page_id}/move`]: ({ path }) =>
        apiFailure(path.page_id === page(4) ? "page_trashed" : "forbidden"),
    });
    await expect(actions.moveAll.mutateAsync([2, 3, 4].map(into))).rejects.toThrow();
    expect(refused).toHaveBeenCalledTimes(2);
  });

  it("are not said to be moved when one was refused, whatever else is asked", async () => {
    await start(3);
    mockApi({
      [`POST ${P}/{page_id}/move`]: ({ path }) =>
        apiFailure(path.page_id === page(2) ? "access_would_change" : "forbidden"),
    });
    const moved = actions.moveAll.mutateAsync([into(2), into(3)]);
    await expect(moved).rejects.toMatchObject({ body: { code: "forbidden" } });
    expect(ask).toHaveBeenCalledOnce();
    expect(refused).toHaveBeenCalledOnce();
  });
});

describe("several pages that go to the trash together", () => {
  it("go with one request, or all stay", async () => {
    await start(3);
    const api = mockApi({ [`POST ${W}/trash`]: () => apiFailure("forbidden") });
    await expect(actions.trashAll.mutateAsync([page(1), page(2)])).rejects.toThrow();
    expect(left()).toBe(3);
    expect(refused).toHaveBeenCalledOnce();
    api.mock({ [`POST ${W}/trash`]: ({ body }) => pagesInTrash(body) });
    await actions.trashAll.mutateAsync([page(1), page(2)]);
    expect(left()).toBe(1);
    expect(api.calls(`POST ${W}/trash`)).toHaveLength(2);
  });

  it("go in as many requests as the server needs for them", async () => {
    const count = limits.several_pages + 1;
    await start(count);
    const api = mockApi({ [`POST ${W}/trash`]: ({ body }) => pagesInTrash(body) });
    const all = Array.from({ length: count }, (_, at) => page(at + 1));
    await actions.trashAll.mutateAsync(all);
    expect(api.calls(`POST ${W}/trash`).map(({ body }) => body)).toEqual([
      { page_ids: all.slice(0, -1) },
      { page_ids: all.slice(-1) },
    ]);
    expect(left()).toBe(0);
  });
});

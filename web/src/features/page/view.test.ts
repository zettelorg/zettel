import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import type { Page, PageNode } from "@/api/types";
import { testTime } from "@/test/ids";
import { ana, aPage, page_id } from "@/test/sharing";

import { pageView, type Asked } from "./view";

const nothing: Asked = { data: undefined, error: null };
const plan = aPage();
const inTree: PageNode = { ...plan.node, title: "Plan, renamed" };
const trashed: Page = {
  ...plan,
  state: {
    state: "trashed",
    at: testTime("2026-12-22T10:00:00Z"),
    by: { user_id: ana, display_name: "Ana" },
  },
};
const notFound = new ApiError(404, "gone", {
  code: "not_found",
  message: "gone",
  field: null,
  made: null,
});
const down = new ApiError(503, "down", {
  code: "unavailable",
  message: "down",
  field: null,
  made: null,
});

describe("what the screen makes of what it knows about a page", () => {
  it("is missing for an address that names no page", () => {
    expect(pageView({ id: null, node: undefined, asked: nothing })).toEqual({
      status: "missing",
    });
  });

  it("knows nothing before the tree or the server said anything", () => {
    expect(pageView({ id: page_id, node: undefined, asked: nothing })).toEqual({
      status: "loading",
    });
  });

  it("shows the page from the tree before the page's own answer is there", () => {
    expect(pageView({ id: page_id, node: inTree, asked: nothing })).toEqual({
      status: "open",
      node: inTree,
      state: { state: "live" },
      shared: false,
    });
  });

  it("prefers the tree's title, which also holds what the person just changed", () => {
    const view = pageView({
      id: page_id,
      node: inTree,
      asked: { data: plan, error: null },
    });
    expect(view).toMatchObject({ status: "open", node: inTree });
  });

  it("shows a page the tree does not hold from its own answer", () => {
    const view = pageView({
      id: page_id,
      node: undefined,
      asked: { data: plan, error: null },
    });
    expect(view).toMatchObject({ status: "open", node: plan.node, state: { state: "live" } });
  });

  it("shows a trashed page as the server says it, whatever the tree still holds", () => {
    const asked = { data: trashed, error: null };
    for (const node of [undefined, inTree]) {
      expect(pageView({ id: page_id, node, asked })).toMatchObject({
        status: "open",
        node: trashed.node,
        state: trashed.state,
      });
    }
  });

  it.each([
    ["nothing else is known", undefined, undefined],
    ["the tree still holds it", inTree, undefined],
    ["an earlier answer is still kept", inTree, plan],
  ])("is missing once the server says there is no such page, also when %s", (_when, node, data) => {
    expect(pageView({ id: page_id, node, asked: { data, error: notFound } })).toEqual({
      status: "missing",
    });
  });

  it("says that it failed when the server could not be asked and nothing is known", () => {
    expect(
      pageView({
        id: page_id,
        node: undefined,
        asked: { data: undefined, error: down },
      }),
    ).toEqual({ status: "failed", error: down });
  });

  it("takes the page's own word for whether a public link shows it, which the tree may not have heard", () => {
    const linked: Page = { ...plan, node: { ...plan.node, is_public: true } };
    // Nothing announces a link that was made: the tree still has the page as it was.
    expect(
      pageView({ id: page_id, node: inTree, asked: { data: linked, error: null } }),
    ).toMatchObject({ node: inTree, shared: true });
    // And one that has ended.
    const marked: PageNode = { ...inTree, is_public: true };
    expect(
      pageView({ id: page_id, node: marked, asked: { data: plan, error: null } }),
    ).toMatchObject({ shared: false });
    // Until the page has answered, the tree is all that is known.
    expect(pageView({ id: page_id, node: marked, asked: nothing })).toMatchObject({ shared: true });
  });

  it("goes on showing what is known when the server could not be asked again", () => {
    const view = pageView({
      id: page_id,
      node: inTree,
      asked: { data: undefined, error: down },
    });
    expect(view).toMatchObject({ status: "open", node: inTree });
  });
});

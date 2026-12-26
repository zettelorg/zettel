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
const notFound = new ApiError(404, "gone", { code: "not_found", message: "gone", field: null });
const down = new ApiError(503, "down", { code: "unavailable", message: "down", field: null });

describe("what the screen makes of what it knows about a page", () => {
  it("is missing for an address that names no page", () => {
    expect(pageView({ id: null, node: undefined, asked: nothing, taken: false })).toEqual({
      status: "missing",
    });
  });

  it("knows nothing before the tree or the server said anything", () => {
    expect(pageView({ id: page_id, node: undefined, asked: nothing, taken: false })).toEqual({
      status: "loading",
    });
  });

  it("shows the page from the tree before the page's own answer is there", () => {
    expect(pageView({ id: page_id, node: inTree, asked: nothing, taken: false })).toEqual({
      status: "open",
      node: inTree,
      state: { state: "live" },
      answered: false,
    });
  });

  it("prefers the tree's title, which also holds what the person just changed", () => {
    const view = pageView({
      id: page_id,
      node: inTree,
      asked: { data: plan, error: null },
      taken: false,
    });
    expect(view).toMatchObject({ status: "open", node: inTree, answered: true });
  });

  it("shows a page the tree does not hold from its own answer", () => {
    const view = pageView({
      id: page_id,
      node: undefined,
      asked: { data: plan, error: null },
      taken: false,
    });
    expect(view).toMatchObject({ status: "open", node: plan.node, state: { state: "live" } });
  });

  it("shows a trashed page as the server says it, whatever the tree still holds", () => {
    const asked = { data: trashed, error: null };
    for (const node of [undefined, inTree]) {
      expect(pageView({ id: page_id, node, asked, taken: false })).toMatchObject({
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
    expect(pageView({ id: page_id, node, asked: { data, error: notFound }, taken: false })).toEqual(
      {
        status: "missing",
      },
    );
  });

  it("is missing as soon as the workspace says that the page was taken away, whatever is still kept", () => {
    const asked = { data: plan, error: null };
    expect(pageView({ id: page_id, node: inTree, asked, taken: true })).toEqual({
      status: "missing",
    });
  });

  it("says that it failed when the server could not be asked and nothing is known", () => {
    expect(
      pageView({
        id: page_id,
        node: undefined,
        asked: { data: undefined, error: down },
        taken: false,
      }),
    ).toEqual({ status: "failed", error: down });
  });

  it("goes on showing what is known when the server could not be asked again", () => {
    const view = pageView({
      id: page_id,
      node: inTree,
      asked: { data: undefined, error: down },
      taken: false,
    });
    expect(view).toMatchObject({ status: "open", node: inTree });
  });
});

import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";

import { DoneBefore } from "./errors";
import { request } from "./request";
import type { PageProperty, Property, PropertyOption, RowMove } from "./types";

const W = "/api/workspaces/{workspace_id}";
const workspace_id = testId("WorkspaceId", 1);
const page_id = testId("PageId", 7);
const property_id = testId("PropertyId", 3);

const failureOf = (sent: Promise<unknown>) => sent.catch((error: unknown) => error);

const doing: PropertyOption = { id: testId("OptionId", 5), name: "Doing", color: "blue" };
const status: Property = {
  id: property_id,
  name: "Status",
  kind: { kind: "select", options: [doing] },
  home: { home: "workspace" },
};
const other: Property = { ...status, id: testId("PropertyId", 4), name: "Kind" };

describe("a change to a property that the server has made before", () => {
  it("answers with the property that it made, among those of the workspace", async () => {
    mockApi({
      [`POST ${W}/properties`]: () =>
        apiFailure("already_done", { made: { kind: "property", property_id } }),
      [`GET ${W}/properties`]: () => listOf([other, status]),
    });
    const body = { name: "Status", kind: { kind: "select" } } as const;
    expect(await request(`POST ${W}/properties`, { path: { workspace_id }, body })).toEqual(status);
  });

  it("answers with the option that it made, which is in its property", async () => {
    mockApi({
      [`POST ${W}/properties/{property_id}/options`]: () =>
        apiFailure("already_done", { made: { kind: "option", option_id: doing.id } }),
      [`GET ${W}/properties`]: () => listOf([other, status]),
    });
    const path = { workspace_id, property_id };
    const body = { name: "Doing", color: { color: "by_name" }, to: { to: "last" } } as const;
    expect(await request(`POST ${W}/properties/{property_id}/options`, { path, body })).toEqual(
      doing,
    );
  });

  it("answers with the column of a property that was there before, which nothing made", async () => {
    mockApi({
      [`POST ${W}/databases/{page_id}/columns`]: () => apiFailure("already_done"),
      [`GET ${W}/databases/{page_id}`]: () => ({
        page_id,
        columns: [other, status],
        views: [],
        deleted: [],
      }),
    });
    const path = { workspace_id, page_id };
    const body = { column: "existing", property_id, to: { to: "last" } } as const;
    expect(await request(`POST ${W}/databases/{page_id}/columns`, { path, body })).toEqual(status);
  });

  it("answers with what the page has of it now", async () => {
    const has: PageProperty = { ...status, now: { now: "empty" } };
    mockApi({
      [`PATCH ${W}/pages/{page_id}/properties/{property_id}`]: () => apiFailure("already_done"),
      [`GET ${W}/pages/{page_id}/properties`]: () => listOf([{ ...has, ...other }, has]),
    });
    const path = { workspace_id, page_id, property_id };
    const body = { edit: "clear" } as const;
    expect(
      await request(`PATCH ${W}/pages/{page_id}/properties/{property_id}`, { path, body }),
    ).toEqual({ now: "empty" });
  });

  it("says that it was done when the property is not among those that are read again", async () => {
    mockApi({
      [`POST ${W}/properties/{property_id}/restore`]: () => apiFailure("already_done"),
      [`GET ${W}/properties`]: () => listOf([other]),
    });
    const path = { workspace_id, property_id };
    const failure = await failureOf(
      request(`POST ${W}/properties/{property_id}/restore`, { path }),
    );
    expect(failure).toBeInstanceOf(DoneBefore);
  });

  it("says that it was done where only the first answer tells which rows changed", async () => {
    mockApi({
      [`PATCH ${W}/databases/{page_id}/rows/{row_page_id}`]: () => apiFailure("already_done"),
    });
    const path = { workspace_id, page_id, row_page_id: testId("PageId", 8) };
    const body: RowMove = { values: [], order: { order: "keep" } };
    const failure = await failureOf(
      request(`PATCH ${W}/databases/{page_id}/rows/{row_page_id}`, { path, body }),
    );
    expect(failure).toBeInstanceOf(DoneBefore);
  });
});

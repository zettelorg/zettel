import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { pageInTrash } from "@/test/pages";

import { DoneBefore } from "./errors";
import { request } from "./request";
import type { PageProperty, Property, PropertyOption } from "./types";

const W = "/api/workspaces/{workspace_id}";
const workspace_id = testId("WorkspaceId", 1);
const page_id = testId("PageId", 7);
const property_id = testId("PropertyId", 3);

const failureOf = (sent: Promise<unknown>) => sent.catch((error: unknown) => error);

const doing: PropertyOption = { id: testId("OptionId", 5), name: "Doing", color: "blue" };
const status: Property = {
  id: property_id,
  name: "Status",
  kind: "select",
  options: [doing],
  home: "workspace",
};
const other: Property = { ...status, id: testId("PropertyId", 4), name: "Kind" };

describe("a change to a property that the server has made before", () => {
  it("answers with the property that it made", async () => {
    mockApi({
      [`POST ${W}/properties`]: () =>
        apiFailure("already_done", { made: { kind: "property", property_id } }),
      [`GET ${W}/properties/{property_id}`]: () => ({ ...status, deleted_options: [] }),
    });
    const body = { name: "Status", kind: "select" } as const;
    expect(await request(`POST ${W}/properties`, { path: { workspace_id }, body })).toEqual(status);
  });

  it("answers with the option that it made, which is in its property", async () => {
    mockApi({
      [`POST ${W}/properties/{property_id}/options`]: () =>
        apiFailure("already_done", { made: { kind: "option", option_id: doing.id } }),
      [`GET ${W}/properties/{property_id}`]: () => ({ ...status, deleted_options: [] }),
    });
    const path = { workspace_id, property_id };
    const body = { name: "Doing" } as const;
    expect(await request(`POST ${W}/properties/{property_id}/options`, { path, body })).toEqual(
      doing,
    );
  });

  // One that belongs to a database is not among the properties of the workspace.
  it("answers with a column that was changed as it is now", async () => {
    const column = { ...status, home: "database", database_id: page_id } as const;
    mockApi({
      [`PATCH ${W}/properties/{property_id}`]: () => apiFailure("already_done"),
      [`GET ${W}/properties/{property_id}`]: () => ({ ...column, deleted_options: [] }),
    });
    const path = { workspace_id, property_id };
    const body = { name: "Status", expected_name: "State" } as const;
    expect(await request(`PATCH ${W}/properties/{property_id}`, { path, body })).toEqual(column);
  });

  it("answers with the column of a property that was there before, which nothing made", async () => {
    mockApi({
      [`POST ${W}/databases/{page_id}/columns`]: () => apiFailure("already_done"),
      [`GET ${W}/databases/{page_id}`]: () => ({
        ...pageInTrash(page_id),
        columns: [other, status],
        views: [],
        deleted: [],
      }),
    });
    const path = { workspace_id, page_id };
    const body = { property: "Status" } as const;
    expect(await request(`POST ${W}/databases/{page_id}/columns`, { path, body })).toEqual(status);
  });

  it("answers with what the page has now of what was changed, and of nothing else", async () => {
    const has: PageProperty = { ...status, value: { kind: "select", option: doing } };
    mockApi({
      [`PATCH ${W}/pages/{page_id}/properties`]: () => apiFailure("already_done"),
      [`GET ${W}/pages/{page_id}/properties`]: () => listOf([{ ...has, ...other }, has]),
    });
    const path = { workspace_id, page_id };
    const body = { values: { [property_id]: doing.id }, expected: { [property_id]: "" } };
    expect(await request(`PATCH ${W}/pages/{page_id}/properties`, { path, body })).toEqual({
      id: page_id,
      values: [{ property_id, name: "Status", value: has.value }],
    });
  });

  it("says that it was done when the option is gone by now", async () => {
    mockApi({
      [`POST ${W}/properties/{property_id}/options/{option_id}/restore`]: () =>
        apiFailure("already_done"),
      [`GET ${W}/properties/{property_id}`]: () => ({
        ...status,
        options: [],
        deleted_options: [],
      }),
    });
    const path = { workspace_id, property_id, option_id: doing.id };
    const failure = await failureOf(
      request(`POST ${W}/properties/{property_id}/options/{option_id}/restore`, { path }),
    );
    expect(failure).toBeInstanceOf(DoneBefore);
  });

  it("answers with a row that was moved as it is now, without the values that it has not", async () => {
    const page = pageInTrash(testId("PageId", 8));
    mockApi({
      [`PATCH ${W}/databases/{page_id}/rows/{row_page_id}`]: () => apiFailure("already_done"),
      [`GET ${W}/pages/{page_id}`]: () => page,
      [`GET ${W}/pages/{page_id}/properties`]: () =>
        listOf([
          { ...status, value: { kind: "select", option: doing } },
          { ...other, value: null },
        ]),
    });
    const path = { workspace_id, page_id, row_page_id: page.id };
    const body = { position: "last" } as const;
    const row = await request(`PATCH ${W}/databases/{page_id}/rows/{row_page_id}`, { path, body });
    expect(row).toEqual({
      ...page,
      values: [{ property_id, name: "Status", value: { kind: "select", option: doing } }],
    });
  });

  it("says that it was done where only the first answer tells which rows changed", async () => {
    mockApi({ [`PATCH ${W}/databases/{page_id}/rows`]: () => apiFailure("already_done") });
    const path = { workspace_id, page_id };
    const row = { values: { Status: "" }, expected: { Status: "Doing" } };
    const body = { rows: [{ page_id: testId("PageId", 8), ...row }] };
    const failure = await failureOf(request(`PATCH ${W}/databases/{page_id}/rows`, { path, body }));
    expect(failure).toBeInstanceOf(DoneBefore);
  });
});

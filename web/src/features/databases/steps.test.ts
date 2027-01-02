import { expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { ChangeRows, WorkspaceId } from "@/api/types";
import { testId } from "@/test/ids";

import { History } from "./history";
import { requestsOf } from "./requests";
import { Steps } from "./steps";

const workspace: WorkspaceId = testId("WorkspaceId", 1);
const [one, two, three] = [testId("PageId", 1), testId("PageId", 2), testId("PageId", 3)];
const points = testId("PropertyId", 1);
const taken = new ApiError(409, "no", {
  code: "value_changed",
  message: "no",
  field: null,
  made: null,
});

const row = (page_id: typeof one, value: number) => ({
  page_id,
  values: { [points]: value },
  expected: { [points]: 0 },
});

/** Steps whose rows are changed by a server that says no as soon as a request has one of these rows in it. */
function steps(answer: (body: ChangeRows) => Error | null) {
  const changeMany = vi.fn((body: ChangeRows) => {
    const error = answer(body);
    return error === null ? Promise.resolve({ rows: [], was: body }) : Promise.reject(error);
  });
  const requests = { ...requestsOf(workspace, one), changeMany };
  return {
    changeMany,
    steps: new Steps(requests, { landed: vi.fn(), changed: vi.fn(), placed: vi.fn() }),
  };
}

it("takes back what is left of many when somebody has changed one of them, and does that once more", async () => {
  const { changeMany, steps: all } = steps((body) =>
    body.rows.some(({ page_id }) => page_id === two) ? taken : null,
  );
  const history = new History();
  history.add(all.rows({ rows: [row(one, 1), row(two, 2), row(three, 3)] }, "3 cells"));
  expect(await history.undo()).toEqual({ is: "partly", what: "3 cells", error: taken });
  const alone = changeMany.mock.calls.map(([{ rows }]) => rows.map(({ page_id }) => page_id));
  expect(alone).toEqual([[one, two, three], [three], [two], [one]]);
  changeMany.mockClear();
  expect(await history.redo()).toEqual({ is: "done", what: "3 cells" });
  expect(changeMany).toHaveBeenCalledTimes(2);
});

it("keeps what could not be asked, and takes only that back the next time", async () => {
  let isAway = true;
  const { steps: all, changeMany } = steps((body) =>
    isAway && body.rows[0]?.page_id === one ? new TypeError("fetch failed") : null,
  );
  const history = new History();
  const parts = [one, two].map((page) => all.rows({ rows: [row(page, 1)] }, "a paste"));
  history.add(all.together(parts, "a paste"));
  expect(await history.undo()).toMatchObject({ is: "partly", what: "a paste" });
  isAway = false;
  changeMany.mockClear();
  expect(await history.undo()).toEqual({ is: "done", what: "a paste" });
  expect(changeMany.mock.calls.map(([{ rows }]) => rows[0]?.page_id)).toEqual([one]);
});

it("takes rows back to their places, and has nothing to do once more if that answer got lost", async () => {
  const moveBack = vi.fn(() => Promise.resolve({ now: [], went_along: [], readers: [], was: [] }));
  const hears = { landed: vi.fn(), changed: vi.fn(), placed: vi.fn() };
  const all = new Steps({ ...requestsOf(workspace, one), moveBack }, hears);
  expect(all.places([], "the place of 2 rows")).toBeNull();
  const back = all.places([{ page_ids: [one, two], parent_page_id: three }], "the place of 2 rows");
  const history = new History();
  if (back !== null) history.add(back);
  expect(await history.undo()).toEqual({ is: "done", what: "the place of 2 rows" });
  expect(hears.placed).toHaveBeenCalledTimes(2);
  expect(await history.redo()).toEqual({ is: "nothing" });
});

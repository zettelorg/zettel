import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import type { PublicPage, PublicRow, PublicRowList, PublicValue, PublicView } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";

import { costs, open, plan, ref, S, secret, shared } from "./testing";

const ROWS = `GET ${S}/pages/{page_id}/rows` as const;
const status = testId("PropertyId", 1);
const who = testId("PropertyId", 2);

const view = (changes: Partial<PublicView> = {}): PublicView => ({
  id: testId("ViewId", 1),
  name: "Everything",
  layout: "table",
  title_width: null,
  columns: [
    { property_id: status, name: "Status", kind: "select", width: null },
    { property_id: who, name: "Who", kind: "person", width: 200 },
  ],
  group_by: null,
  ...changes,
});

const tasks = (...views: PublicView[]): PublicPage =>
  shared({
    page: { ...ref(plan, "Tasks"), kind: "database" },
    shows: "page_below_and_values",
    blocks: [],
    database: { views },
  });

const row = (number: number, title: string, changes: Partial<PublicRow> = {}): PublicRow => ({
  ...ref(testId("PageId", number), title),
  values: [
    {
      property_id: status,
      value: { kind: "select", option: { name: "Doing", color: "blue" } },
    },
  ],
  group: null,
  ...changes,
});

const list = (items: PublicRow[], changes: Partial<PublicRowList> = {}): PublicRowList => ({
  items,
  count: items.length,
  groups: [],
  next: null,
  ...changes,
});

describe("a database behind a link that shows values", () => {
  it("is a table of the view, with a way to each row, and no list of pages beside it", async () => {
    const people: PublicValue = { kind: "person", people: ["Ana", null] };
    const first = row(10, "Order seeds");
    const api = mockApi({
      [`GET ${S}`]: () => tasks(view()),
      [ROWS]: () =>
        list([{ ...first, values: [...first.values, { property_id: who, value: people }] }]),
    });
    open(`/shared/${secret}`);
    const table = await screen.findByRole("table", { name: "Everything" });
    expect(
      within(table)
        .getAllByRole("columnheader")
        .map((one) => one.textContent),
    ).toEqual(["Name", "Status", "Who"]);
    const [, line] = within(table).getAllByRole("row");
    expect(line).toHaveTextContent("Order seedsDoingAnaSomeone");
    expect(within(table).getByRole("link", { name: "Order seeds" })).toHaveAttribute(
      "href",
      `/shared/${secret}/${testId("PageId", 10)}`,
    );
    await waitFor(() => expect(screen.queryByText("Pages inside")).toBeNull());
    expect(screen.queryByText("Nothing is written on this page.")).toBeNull();
    expect(api.calls(ROWS)[0]?.query).toMatchObject({ view_id: view().id });
  });

  it("shows another view when the visitor chooses it, and goes on with the rows", async () => {
    const user = userEvent.setup();
    const other = view({ id: testId("ViewId", 2), name: "By name", columns: [] });
    const api = mockApi({
      [`GET ${S}`]: () => tasks(view(), other),
      [ROWS]: ({ query }) => {
        if (query["view_id"] === other.id) return list([row(12, "Compost")]);
        return !("after" in query)
          ? list([row(10, "Order seeds")], { count: 2, next: testId("PageId", 10) })
          : list([row(11, "Dig the beds")], { count: 2 });
      },
    });
    open(`/shared/${secret}`);
    await user.click(await screen.findByRole("button", { name: "Show more rows" }));
    expect(await screen.findByRole("link", { name: "Dig the beds" })).toBeVisible();
    expect(screen.getByRole("link", { name: "Order seeds" })).toBeVisible();
    expect(screen.queryByRole("button", { name: "Show more rows" })).toBeNull();
    const choice = screen.getByRole("group", { name: "Views" });
    await user.click(within(choice).getByRole("button", { name: "By name" }));
    expect(await screen.findByRole("link", { name: "Compost" })).toBeVisible();
    expect(screen.queryByRole("link", { name: "Order seeds" })).toBeNull();
    expect(api.calls(ROWS)).toHaveLength(3);
  });

  it("stays at the view that was chosen when the views have another order by now", async () => {
    const user = userEvent.setup();
    const other = view({ id: testId("ViewId", 2), name: "By name" });
    const third = view({ id: testId("ViewId", 3), name: "Later" });
    vi.useFakeTimers({ toFake: ["Date"] });
    onTestFinished(() => void vi.useRealTimers());
    const AGAIN = `GET ${S}/pages/{page_id}` as const;
    const api = mockApi({
      [`GET ${S}`]: () => tasks(view(), other),
      [AGAIN]: () => tasks(other, third, view()),
      [ROWS]: ({ query }) =>
        list([query["view_id"] === other.id ? row(12, "Compost") : row(10, "Order seeds")]),
    });
    open(`/shared/${secret}`);
    await user.click(await screen.findByRole("button", { name: "By name" }));
    expect(await screen.findByRole("link", { name: "Compost" })).toBeVisible();
    // They come back to the tab when what they read is some seconds old.
    vi.setSystemTime(Date.now() + 60_000);
    act(() => void window.dispatchEvent(new Event("visibilitychange")));
    await screen.findByRole("button", { name: "Later" });
    expect(screen.getByRole("button", { name: "By name" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("link", { name: "Compost" })).toBeVisible();
    expect(api.calls(AGAIN)).toHaveLength(1);
  });

  it("has a table for each group, and asks for the rest of one by itself", async () => {
    const user = userEvent.setup();
    const ana = testId("UserId", 77);
    const group = String(ana);
    const board = view({ layout: "board", group_by: { name: "Who", kind: "person" } });
    const api = mockApi({
      [`GET ${S}`]: () => tasks(board),
      [ROWS]: ({ query }) =>
        query["group"] === group
          ? list([row(11, "Dig the beds", { group })], { count: 2 })
          : list([row(10, "Order seeds", { group }), row(12, "Compost", { group: "none" })], {
              count: 3,
              groups: [
                { group, name: null, count: 2, next: testId("PageId", 10) },
                { group: "none", name: null, count: 1, next: null },
              ],
            }),
    });
    open(`/shared/${secret}`);
    const first = await screen.findByRole("table", { name: "Someone" });
    expect(first).toBeVisible();
    expect(screen.getByRole("heading", { name: "No Who 1" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Show more rows" }));
    expect(await screen.findByRole("link", { name: "Dig the beds" })).toBeVisible();
    expect(api.calls(ROWS)[1]?.query).toMatchObject({ group, after: testId("PageId", 10) });
    expect(screen.queryByRole("button", { name: "Show more rows" })).toBeNull();
  });

  it("says that the rows did not come, and asks again", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      [`GET ${S}`]: () => tasks(view()),
      [ROWS]: () => apiFailure("bad_request"),
    });
    open(`/shared/${secret}`);
    expect(await screen.findByRole("alert")).toHaveTextContent("These rows could not be loaded.");
    api.mock({ [ROWS]: () => list([row(10, "Order seeds")]) });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("link", { name: "Order seeds" })).toBeVisible();
  });

  it("goes on when the last row that had come is gone, which no row comes after any more", async () => {
    const user = userEvent.setup();
    const gone = testId("PageId", 10);
    let isGone = false;
    mockApi({
      [`GET ${S}`]: () => tasks(view()),
      [ROWS]: ({ query }) => {
        if (query["after"] === gone) return apiFailure("bad_request");
        return isGone
          ? list([row(11, "Dig the beds")])
          : list([row(10, "Order seeds")], { count: 2, next: gone });
      },
    });
    open(`/shared/${secret}`);
    const button = await screen.findByRole("button", { name: "Show more rows" });
    isGone = true;
    await user.click(button);
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("link", { name: "Dig the beds" })).toBeVisible();
    expect(screen.queryByRole("link", { name: "Order seeds" })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it.each([
    ["and has more rows", true],
    ["and has all of its rows now", false],
  ])("does so in a group as well, which is read anew %s", async (_how, isLong) => {
    const user = userEvent.setup();
    const [gone, next, last] = [10, 11, 12].map((number) => testId("PageId", number));
    const group = "true";
    let isGone = false;
    const api = mockApi({
      [`GET ${S}`]: () => tasks(view({ group_by: { name: "Paid", kind: "checkbox" } })),
      [ROWS]: ({ query }) => {
        if (query["after"] === gone) return apiFailure("bad_request");
        if (query["group"] === group) return list([row(12, "Compost", { group })], { count: 2 });
        const first = isGone
          ? row(11, "Dig the beds", { group })
          : row(10, "Order seeds", { group });
        const count = isGone && !isLong ? 1 : 2;
        const on = isGone ? (isLong ? next : null) : gone;
        return list([first], { count, groups: [{ group, name: null, count, next: on ?? null }] });
      },
    });
    open(`/shared/${secret}`);
    const button = await screen.findByRole("button", { name: "Show more rows" });
    isGone = true;
    await user.click(button);
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("link", { name: "Dig the beds" })).toBeVisible();
    if (isLong) expect(await screen.findByRole("link", { name: "Compost" })).toBeVisible();
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(screen.getAllByRole("link", { name: "Dig the beds" })).toHaveLength(1);
    expect(screen.queryByRole("link", { name: "Order seeds" })).toBeNull();
    expect(api.calls(ROWS).every(({ query }) => query["after"] !== last)).toBe(true);
  });

  it("has what a row has below its title", async () => {
    mockApi({
      [`GET ${S}/pages/{page_id}`]: () =>
        shared({
          page: ref(costs, "Order seeds"),
          path: [{ ...ref(plan, "Tasks"), kind: "database" }],
          shows: "page_below_and_values",
          values: [
            { name: "Paid", value: { kind: "checkbox", ticked: true } },
            { name: "Shop", value: { kind: "url", url: "https://www.example.org/seeds/" } },
            { name: "Goes with", value: { kind: "relation", pages: [ref(plan, "Tasks")] } },
          ],
        }),
      [`GET ${S}/pages/{page_id}/below`]: () => ({ items: [], next: null }),
    });
    open(`/shared/${secret}/${costs}`);
    const shop = await screen.findByRole("link", { name: /^example\.org\/seeds/ });
    expect(shop).toHaveAttribute("href", "https://www.example.org/seeds/");
    expect(shop).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(screen.getAllByRole("term").map((one) => one.textContent)).toEqual([
      "Paid",
      "Shop",
      "Goes with",
    ]);
    expect(screen.getAllByRole("definition")[0]).toHaveTextContent("Yes");
  });
});

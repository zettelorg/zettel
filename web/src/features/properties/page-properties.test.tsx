import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { readDay } from "@/api/days";
import type { AccessLevel, PageProperty, Property, PropertyValue } from "@/api/types";
import { runErasers } from "@/lib/erasers";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { addressOf, openApp, W } from "@/test/workspace";

const P = `${W}/pages/{page_id}/properties` as const;
const CHANGE = `PATCH ${W}/pages/{page_id}/properties` as const;
const plan = aNode(7, { title: "Plan" });

const property = (
  n: number,
  name: string,
  kind: Property["kind"],
  more: Partial<Property> = {},
): Property => ({
  id: testId("PropertyId", n),
  name,
  kind,
  home: "workspace",
  ...more,
});
const option = { id: testId("OptionId", 1), name: "Garden", color: "green" } as const;
const area = property(1, "Area", "select", { options: [option] });
const due = property(2, "Due", "date");
const paid = property(3, "Paid", "checkbox");
const note = property(4, "Note", "text");

const has = (one: Property, value: PropertyValue | null): PageProperty => ({ ...one, value });
const day = readDay("2026-05-01");
if (day === null) throw new Error("a day");

const some = () => [
  has(area, { kind: "select", option }),
  has(due, { kind: "date", day, last_day: null }),
  has(paid, null),
  has(note, { kind: "text", text: "Ask Ana" }),
];

/** The answer to a change of one value. */
const answers =
  (one: Property, value: PropertyValue): NonNullable<MockHandlers[typeof CHANGE]> =>
  ({ path }) => ({ id: path.page_id, values: [{ property_id: one.id, name: one.name, value }] });

async function open(items: PageProperty[], level: AccessLevel = "edit", more: MockHandlers = {}) {
  const page = { ...plan, level };
  const app = await openApp({
    pages: [page],
    at: addressOf(page),
    more: {
      [`GET ${P}`]: () => listOf(items),
      [`GET ${W}/properties`]: () => ({ items: [area, due], next: null, deleted: [] }),
      ...more,
    },
  });
  return app;
}
const theList = () => screen.findByRole("region", { name: "Properties" });

describe("the properties of a page", () => {
  it("are a list of names and values under its title", async () => {
    await open(some());
    const list = await theList();
    expect(within(list).getByRole("button", { name: /^Area: ?Garden$/ })).toBeInTheDocument();
    expect(within(list).getByRole("button", { name: /^Due: ?May 1/ })).toBeInTheDocument();
    expect(within(list).getByRole("checkbox", { name: "Paid" })).not.toBeChecked();
  });

  it("show somebody who only reads what there is, and nothing to press", async () => {
    await open(some(), "view");
    const list = await theList();
    expect(list).toHaveTextContent("AreaGarden");
    expect(list).not.toHaveTextContent("Paid");
    expect(within(list).queryByRole("button")).toBeNull();
    expect(within(list).queryByRole("checkbox")).toBeNull();
  });

  it("are not there at all for a reader of a page without any", async () => {
    await open([], "view");
    await screen.findByRole("heading", { level: 1, name: "Plan" });
    expect(screen.queryByRole("region", { name: "Properties" })).toBeNull();
  });

  it("are changed where they stand, and shown at once", async () => {
    const items = some();
    const { user, api } = await open(items, "edit", {
      [CHANGE]: (call) => {
        const value = { kind: "text", text: "Ask Ben" } as const;
        items.splice(3, 1, has(note, value));
        return answers(note, value)(call);
      },
    });
    await user.click(within(await theList()).getByRole("button", { name: /^Note: ?Ask Ana$/ }));
    const field = screen.getByRole("textbox", { name: "Note" });
    await user.clear(field);
    await user.type(field, "Ask Ben{Enter}");
    expect(await screen.findByRole("button", { name: /^Note: ?Ask Ben$/ })).toHaveFocus();
    await waitFor(() => expect(api.calls(CHANGE)).toHaveLength(1));
    expect(api.calls(CHANGE)[0]?.body).toEqual({
      values: { [note.id]: "Ask Ben" },
      expected: { [note.id]: "Ask Ana" },
    });
  });

  it("leave the keyboard where somebody has pressed beside their field", async () => {
    const { user } = await open(some(), "edit", {
      [CHANGE]: answers(note, { kind: "text", text: "Ask Ana" }),
    });
    await user.click(within(await theList()).getByRole("button", { name: /^Note: ?Ask Ana$/ }));
    const title = screen.getByRole("textbox", { name: "Title" });
    await user.click(title);
    expect(screen.queryByRole("textbox", { name: "Note" })).toBeNull();
    expect(title).toHaveFocus();
  });

  it("keep what the server refuses, with its reason", async () => {
    const { user } = await open(some(), "edit", {
      [CHANGE]: () => apiFailure("forbidden", { message: "you may not change this" }),
    });
    await user.click(within(await theList()).getByRole("checkbox", { name: "Paid" }));
    const list = await screen.findByRole("list", { name: "Values that are not saved" });
    expect(list).toHaveTextContent("“Yes” was not saved in Paid. You may not change this");
    await user.click(within(list).getByRole("button", { name: "Discard" }));
    expect(within(await theList()).getByRole("checkbox", { name: "Paid" })).not.toBeChecked();
  });

  it("get one more, with a name and a kind, which is there to be filled in at once", async () => {
    const { user, api } = await open([], "edit", {
      [`POST ${W}/properties`]: ({ body }) => property(9, body.name, body.kind),
    });
    await user.click(await screen.findByRole("button", { name: "Add a property" }));
    await user.type(
      await screen.findByRole("combobox", { name: "Name of the property" }),
      "Budget",
    );
    await user.click(screen.getByRole("option", { name: /^Number/ }));
    expect(await screen.findByRole("textbox", { name: "Budget" })).toHaveFocus();
    expect(api.calls(`POST ${W}/properties`)[0]?.body).toEqual({ name: "Budget", kind: "number" });
  });

  it("keep the first value of one that was only just added, also after a reload", async () => {
    const { user, unmount } = await open([], "edit", {
      [CHANGE]: () => apiFailure("internal"),
      [`GET ${W}/properties`]: () => ({ items: [note], next: null, deleted: [] }),
    });
    await user.click(await screen.findByRole("button", { name: "Add a property" }));
    await user.click(await screen.findByRole("option", { name: "Note" }));
    await user.type(await screen.findByRole("textbox", { name: "Note" }), "Ask Cy{Enter}");
    await screen.findByRole("list", { name: "Values that are not saved" });
    unmount();
    await runErasers();
    // The server does not count it to the page, because it never got a value.
    await open([], "edit", {
      [`GET ${W}/properties`]: () => ({ items: [note], next: null, deleted: [] }),
    });
    const list = await screen.findByRole("list", { name: "Values that are not saved" });
    await waitFor(() => expect(list).toHaveTextContent("“Ask Cy” was saved in Note"));
  });

  it("offer the ones that other pages have", async () => {
    const { user } = await open([has(area, null)]);
    await user.click(await screen.findByRole("button", { name: "Add a property" }));
    const offered = await screen.findByRole("listbox", { name: "Properties" });
    expect(await within(offered).findByRole("option", { name: "Due" })).toBeInTheDocument();
    expect(within(offered).queryByRole("option", { name: "Area" })).toBeNull();
  });

  it("lead somebody who only reads to an address, with Tab as well", async () => {
    const site = property(5, "Site", "url");
    await open([has(site, { kind: "url", url: "https://example.org/a" })], "view");
    const link = await screen.findByRole("link", { name: "example.org/a" });
    expect(link).not.toHaveAttribute("tabindex");
  });

  it("make an option under a name that was typed", async () => {
    const roof = { id: testId("OptionId", 2), name: "Roof", color: "blue" } as const;
    const O = `${W}/properties/{property_id}/options` as const;
    const { user, api } = await open([has(area, null)], "edit", {
      [`POST ${O}`]: () => roof,
      [CHANGE]: answers(area, { kind: "select", option: roof }),
    });
    await user.click(await screen.findByRole("button", { name: /^Area: ?Empty$/ }));
    await user.keyboard("Roof{Enter}");
    await waitFor(() => expect(api.calls(CHANGE)).toHaveLength(1));
    expect(api.calls(`POST ${O}`)[0]?.body).toEqual({ name: "Roof" });
    expect(api.calls(CHANGE)[0]?.body).toEqual({
      values: { [area.id]: roof.id },
      expected: { [area.id]: "" },
    });
  });

  it("are others when somebody else has changed them", async () => {
    let text = "Ask Ana";
    const { say } = await open([], "edit", {
      [`GET ${P}`]: () => listOf([has(note, { kind: "text", text })]),
    });
    await screen.findByRole("button", { name: /^Note: ?Ask Ana$/ });
    text = "Ask Cy";
    act(() => say({ type: "values_changed", page_ids: [plan.id] }));
    expect(await screen.findByRole("button", { name: /^Note: ?Ask Cy$/ })).toBeInTheDocument();
  });
});

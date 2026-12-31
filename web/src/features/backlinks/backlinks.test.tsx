import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PageList } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { addressOf, openApp, W } from "@/test/workspace";

const BACKLINKS = `GET ${W}/pages/{page_id}/backlinks`;

const plan = aNode(7, { title: "Plan" });
const budget = aNode(8, { title: "Budget", icon: "💰" });
const diary = aNode(9, { title: "Diary" });

function open(list: () => PageList | ReturnType<typeof apiFailure>, more: MockHandlers = {}) {
  return openApp({
    // The tree knows the diary under a newer title than the list of links does.
    pages: [plan, budget, { ...diary, title: "Diary 2026" }],
    at: addressOf(plan),
    more: { [BACKLINKS]: list, ...more },
  });
}

const section = () => screen.findByRole("region", { name: "Linked from" });

describe("the pages that link to a page", () => {
  it("are listed at its foot, with the titles the tree has now, each as a link", async () => {
    await open(() => ({ items: [budget, diary], next: null }));
    const links = within(await section()).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(["💰Budget", "Diary 2026"]);
    expect(links[1]).toHaveAttribute("href", expect.stringContaining("/w/family/p/diary-2026-"));
  });

  it("are nothing at all while no page links here", async () => {
    const { api } = await open(() => ({ items: [], next: null }));
    await waitFor(() => expect(api.calls(BACKLINKS)).not.toHaveLength(0));
    await screen.findByRole("heading", { name: "Plan" });
    expect(screen.queryByRole("region", { name: "Linked from" })).not.toBeInTheDocument();
  });

  it("come in parts, and the next part is asked for by its last id", async () => {
    const { user, api } = await open(() => ({ items: [], next: null }), {
      [BACKLINKS]: ({ query }): PageList =>
        query["after"] === undefined
          ? { items: [budget], next: budget.id }
          : { items: [diary], next: null },
    });
    const links = await section();
    await user.click(within(links).getByRole("button", { name: "Show more" }));
    await waitFor(() => expect(within(links).getAllByRole("link")).toHaveLength(2));
    expect(api.calls(BACKLINKS).at(-1)?.query).toEqual({ after: budget.id });
    expect(within(links).queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
    // The button is gone with the last part: the focus is on the first page that came.
    await waitFor(() => expect(within(links).getAllByRole("link")[1]).toHaveFocus());
  });

  it("say in one quiet line that they could not be loaded, which is not the same as none", async () => {
    let fail = true;
    const { user } = await open(() =>
      fail ? apiFailure("unavailable") : { items: [budget], next: null },
    );
    const line = await screen.findByText(/The pages that link here could not be loaded\./);
    // A line, and nothing around it: no heading, no part of the page of its own.
    expect(line.tagName).toBe("P");
    expect(screen.queryByRole("region", { name: "Linked from" })).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    fail = false;
    await user.click(within(line).getByRole("button", { name: "Try again" }));
    expect(
      await within(await section()).findByRole("link", { name: /Budget/ }),
    ).toBeInTheDocument();
  });

  it("are asked for again when the reader may open more or less than before", async () => {
    let pages = [budget, diary];
    const { say } = await open(() => ({ items: pages, next: null }));
    const links = await section();
    expect(within(links).getAllByRole("link")).toHaveLength(2);
    // The diary is taken away from the reader: its title must not stay on the screen.
    pages = [budget];
    say({ type: "access_changed" });
    await waitFor(() => expect(within(links).getAllByRole("link")).toHaveLength(1));
    expect(links).not.toHaveTextContent("Diary");
  });

  it("say that the list could not be brought up to date, and ask for all of it again", async () => {
    let fail = false;
    const { say, user, api } = await open(
      () => (fail ? apiFailure("unavailable") : { items: [budget], next: null }),
      { [`GET ${W}/pages`]: () => listOf([budget]) },
    );
    const links = await section();
    fail = true;
    say({ type: "pages_changed", page_ids: [budget.id] });
    const line = await within(links).findByText(/This list could not be brought up to date\./);
    // What was known stays, and is not called "more".
    expect(within(links).getAllByRole("link")).toHaveLength(1);
    expect(links).not.toHaveTextContent("More pages");
    fail = false;
    const before = api.calls(BACKLINKS).length;
    await user.click(within(line).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(api.calls(BACKLINKS).length).toBeGreaterThan(before));
    await waitFor(() => expect(links).not.toHaveTextContent("could not be brought up to date"));
  });

  it("are asked for again when a page changes: a link is told by nothing else", async () => {
    let pages = [budget];
    const { say } = await open(() => ({ items: pages, next: null }), {
      [`GET ${W}/pages`]: () => listOf([diary]),
    });
    const links = await section();
    expect(within(links).getAllByRole("link")).toHaveLength(1);
    pages = [budget, diary];
    say({ type: "pages_changed", page_ids: [diary.id] });
    await waitFor(() => expect(within(links).getAllByRole("link")).toHaveLength(2));
    pages = [diary];
    say({ type: "pages_removed", page_ids: [budget.id] });
    await waitFor(() => expect(within(links).getAllByRole("link")).toHaveLength(1));
  });

  it("are not asked for by a rename of something else that changes no page", async () => {
    const { say, api } = await open(() => ({ items: [budget], next: null }));
    await section();
    const before = api.calls(BACKLINKS).length;
    say({ type: "favorites_changed" });
    say({ type: "members_changed" });
    await screen.findByRole("heading", { name: "Plan" });
    expect(api.calls(BACKLINKS)).toHaveLength(before);
  });
});

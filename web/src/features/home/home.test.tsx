import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Favorite, PageNode, RecentPage } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { daysFromNow } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aChild, aNode, aPart, testPosition } from "@/test/pages";
import { addressOf, openApp, P, W, type Opening } from "@/test/workspace";
import { settle } from "@/test/rest";

import { moved, without } from "./favourites";

const plan = aNode(1, { title: "Plan" });
const budget = aChild(2, 1, { title: "Budget", icon: "🌱" });
const notes = aNode(3, { title: "Notes" });
const pages = [plan, budget, notes];

const favourite = (page: PageNode, at: number): Favorite => ({
  page_id: page.id,
  position: testPosition(`a${at}`),
});
const visit = (page: PageNode, daysAgo: number): RecentPage => ({
  page_id: page.id,
  visited_at: daysFromNow(-daysAgo),
  score_milli: 1000,
});

/** Opens the workspace with these favourites, which the server changes as it is told. */
async function open(favourites: Favorite[], more: Opening["more"] = {}, at?: string) {
  let kept = favourites;
  const app = await openApp({
    pages,
    ...(at !== undefined && { at }),
    more: {
      [`GET ${W}/favorites`]: () => listOf(kept),
      [`GET ${W}/recent`]: () => listOf([visit(budget, 2), visit(notes, 5)]),
      // The server keeps the order it is asked for.
      [`PUT ${P}/{page_id}/favorite`]: ({ path, body }) => {
        kept = [...moved(kept, path.page_id, body.order)];
        return null;
      },
      [`DELETE ${P}/{page_id}/favorite`]: ({ path }) => {
        kept = [...without(kept, path.page_id)];
        return null;
      },
      ...more,
    },
  });
  return {
    ...app,
    /** What the server answers from now on, and tells the socket. */
    serverHas: (next: Favorite[]) => {
      kept = next;
      app.say({ type: "favorites_changed" });
    },
  };
}

/** The sidebar's own list: the home screen behind it shows the favourites too. */
const sidebar = () => within(screen.getByRole("navigation", { name: "Workspace" }));
const section = () => sidebar().findByRole("region", { name: "Favourites" });
const names = async () =>
  within(await section())
    .getAllByRole("link")
    .map((link) => link.textContent);

describe("a database among pages", () => {
  const tasks = aNode(4, { title: "Tasks", kind: "database" });

  it("has the sign of a table wherever it is listed, and a page that of a sheet", async () => {
    await open([favourite(tasks, 0), favourite(notes, 1)], {
      [`GET ${W}/tree`]: () => aPart([...pages, tasks]),
      [`GET ${W}/recent`]: () => listOf([visit(tasks, 1), visit(notes, 2)]),
    });
    const signs = (name: string) =>
      screen.getAllByRole("link", { name: new RegExp(`^${name}`) }).map(
        (link) =>
          link
            .querySelector("svg")
            ?.getAttribute("class")
            ?.match(/lucide-\S+/)?.[0],
      );
    // In both lists of the sidebar, and in both beside it.
    await waitFor(() => expect(signs("Tasks")).toHaveLength(4));
    expect(new Set(signs("Tasks"))).toEqual(new Set(["lucide-table-2"]));
    expect(new Set(signs("Notes"))).toEqual(new Set(["lucide-file-text"]));
  });
});

describe("the favourites in the sidebar", () => {
  it("lists them in the person's order, as links to their pages", async () => {
    await open([favourite(notes, 0), favourite(budget, 1)]);
    await waitFor(async () => expect(await names()).toEqual(["Notes", "🌱Budget"]));
    const link = within(await section()).getByRole("link", { name: "Budget" });
    expect(link).toHaveAttribute("href", addressOf(budget));
  });

  it("is not there without favourites", async () => {
    await open([]);
    await screen.findByRole("tree", { name: "Pages" });
    expect(sidebar().queryByRole("region", { name: "Favourites" })).not.toBeInTheDocument();
  });

  it("leaves out a page the reader can no longer open", async () => {
    const { say } = await open([favourite(notes, 0), favourite(budget, 1)]);
    await waitFor(async () => expect(await names()).toHaveLength(2));
    say({ type: "pages_removed", page_ids: [notes.id] });
    await waitFor(async () => expect(await names()).toEqual(["🌱Budget"]));
  });

  it("moves one with Alt and an arrow, at once, and asks the server for that place", async () => {
    // The server takes its time: what is on screen meanwhile is not its answer.
    let answer: () => void = () => undefined;
    const answered = new Promise<null>((resolve) => (answer = () => resolve(null)));
    const { user, api } = await open(
      [favourite(notes, 0), favourite(budget, 1), favourite(plan, 2)],
      { [`PUT ${P}/{page_id}/favorite`]: () => answered },
    );
    await waitFor(async () => expect(await names()).toHaveLength(3));
    within(await section())
      .getByRole("link", { name: "Notes" })
      .focus();
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(async () => expect(await names()).toEqual(["🌱Budget", "Notes", "Plan"]));
    await waitFor(() => expect(api.calls(`PUT ${P}/{page_id}/favorite`)).toHaveLength(1));
    answer();
    expect(api.calls(`PUT ${P}/{page_id}/favorite`)[0]).toMatchObject({
      path: { page_id: notes.id },
      body: { order: { to: "before", page_id: plan.id } },
    });
  });

  it("sends two changes one after the other: the second is about the order the first left", async () => {
    const answers: (() => void)[] = [];
    const { user, api } = await open(
      [favourite(notes, 0), favourite(budget, 1), favourite(plan, 2)],
      {
        [`PUT ${P}/{page_id}/favorite`]: () =>
          new Promise<null>((resolve) => answers.push(() => resolve(null))),
      },
    );
    await waitFor(async () => expect(await names()).toHaveLength(3));
    within(await section())
      .getByRole("link", { name: "Notes" })
      .focus();
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(async () => expect(await names()).toEqual(["🌱Budget", "Notes", "Plan"]));
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(async () => expect(await names()).toEqual(["🌱Budget", "Plan", "Notes"]));
    // Both are on screen, and the server has only been asked for the first.
    await waitFor(() => expect(answers).toHaveLength(1));
    await settle();
    expect(api.calls(`PUT ${P}/{page_id}/favorite`)).toHaveLength(1);
    answers[0]?.();
    await waitFor(() => expect(api.calls(`PUT ${P}/{page_id}/favorite`)).toHaveLength(2));
    expect(api.calls(`PUT ${P}/{page_id}/favorite`)[1]?.body).toEqual({ order: { to: "last" } });
    answers[1]?.();
  });

  it("puts one back where it was when the server refuses", async () => {
    const { user } = await open([favourite(notes, 0), favourite(budget, 1)], {
      [`PUT ${P}/{page_id}/favorite`]: () => apiFailure("not_found"),
    });
    await waitFor(async () => expect(await names()).toHaveLength(2));
    within(await section())
      .getByRole("link", { name: "Budget" })
      .focus();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    await waitFor(async () => expect(await names()).toEqual(["Notes", "🌱Budget"]));
  });

  it("moves and removes one from its menu", async () => {
    const { user, api } = await open([favourite(notes, 0), favourite(budget, 1)]);
    await waitFor(async () => expect(await names()).toHaveLength(2));
    await user.click(within(await section()).getByRole("button", { name: "More for Budget" }));
    await user.click(await screen.findByRole("menuitem", { name: "Move up" }));
    await waitFor(async () => expect(await names()).toEqual(["🌱Budget", "Notes"]));
    await waitFor(() =>
      expect(api.calls(`PUT ${P}/{page_id}/favorite`)[0]?.body).toEqual({ order: { to: "first" } }),
    );

    await user.click(within(await section()).getByRole("button", { name: "More for Notes" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove from favourites" }));
    await waitFor(async () => expect(await names()).toEqual(["🌱Budget"]));
    expect(api.calls(`DELETE ${P}/{page_id}/favorite`)[0]?.path).toMatchObject({
      page_id: notes.id,
    });
  });

  it("follows what the person changed elsewhere", async () => {
    const { serverHas } = await open([favourite(notes, 0)]);
    await waitFor(async () => expect(await names()).toEqual(["Notes"]));
    serverHas([favourite(plan, 0), favourite(notes, 1)]);
    await waitFor(async () => expect(await names()).toEqual(["Plan", "Notes"]));
  });
});

describe("the home of a workspace", () => {
  const list = (name: string) => screen.findByRole("region", { name });

  it("lists the pages opened last with where they are and when, and the favourites", async () => {
    await open([favourite(notes, 0)]);
    expect(await screen.findByRole("heading", { level: 1, name: "Family" })).toBeVisible();
    const main = within(screen.getByRole("main"));
    const recent = within(await main.findByRole("region", { name: "Recently opened" }));
    await waitFor(() =>
      expect(recent.getAllByRole("link").map((link) => link.textContent)).toEqual([
        "🌱BudgetEngineering / Plan2 days ago",
        "NotesEngineering5 days ago",
      ]),
    );
    const kept = within(await main.findByRole("region", { name: "Favourites" }));
    expect(kept.getByRole("link", { name: /Notes/ })).toHaveAttribute("href", addressOf(notes));
  });

  it("says what each list is for while it is empty", async () => {
    await open([], { [`GET ${W}/recent`]: () => listOf([]) });
    expect(await screen.findByText(/The pages you open are listed here/)).toBeVisible();
    expect(screen.getByText(/Mark a page as a favourite from its menu/)).toBeVisible();
  });

  it("says when a list could not be loaded, and tries again when asked", async () => {
    let fails = true;
    const { user } = await open([], {
      [`GET ${W}/recent`]: () => (fails ? apiFailure("unavailable") : listOf([visit(notes, 1)])),
    });
    const recent = within(await list("Recently opened"));
    await recent.findByText(/could not be loaded/);
    fails = false;
    await user.click(recent.getByRole("button", { name: "Try again" }));
    expect(await recent.findByRole("link", { name: /Notes/ })).toBeVisible();
  });
});

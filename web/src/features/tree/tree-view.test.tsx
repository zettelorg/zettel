import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { atTop } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";

import { aChild, aDetached, aNode, aPart, manyNodes } from "./testing";
import { addressOf, mine, openTree, P, row, rowNames, showRows, W } from "./view-testing";

const page = (n: number) => testId("PageId", n);
const inPrivate = atTop(mine.id);

// Engineering: Plan (1) > Budget (2) > Flights (3); Notes (4). Private: Diary (5).
const family = [
  aNode(1, { title: "Plan" }),
  aChild(2, 1, { title: "Budget" }),
  aChild(3, 2, { title: "Flights" }),
  aNode(4, { title: "Notes" }),
  aNode(5, { title: "Diary", ...inPrivate }),
];

function held<Answer>() {
  let release: (answer: Answer) => void = () => undefined;
  const promise = new Promise<Answer>((resolve) => (release = resolve));
  return { promise, release };
}

describe("the tree in the sidebar", () => {
  it("is a tree: every row says its level, its place and whether it is open", async () => {
    await openTree({ pages: family });
    expect(rowNames()).toEqual(["Engineering", "Plan", "Notes", "Private", "Diary"]);
    expect(row("Engineering")).toHaveAttribute("aria-expanded", "true");
    expect(row("Engineering")).toHaveAttribute("aria-level", "1");
    expect(row("Engineering")).toHaveAttribute("aria-setsize", "2");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "false");
    expect(row("Plan")).toHaveAttribute("aria-level", "2");
    expect(row("Notes")).toHaveAttribute("aria-posinset", "2");
    expect(row("Notes")).toHaveAttribute("aria-setsize", "2");
    expect(row("Notes")).not.toHaveAttribute("aria-expanded");
    expect(within(row("Plan")).getByRole("link")).toHaveAttribute(
      "href",
      addressOf(family[0] ?? aNode(1)),
    );
  });

  it("has one row that Tab stops on", async () => {
    const { user } = await openTree({ pages: family });
    const stops = () => screen.getAllByRole("treeitem").filter((item) => item.tabIndex === 0);
    expect(stops()).toEqual([row("Engineering")]);
    await user.click(row("Notes"));
    expect(stops()).toEqual([row("Notes")]);
  });

  it("moves with the arrow keys, Home and End, and opens and closes rows", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Engineering").focus());
    await user.keyboard("{ArrowDown}");
    expect(row("Plan")).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{ArrowRight}");
    expect(row("Budget")).toHaveFocus();
    expect(row("Budget")).toHaveAttribute("aria-level", "3");
    await user.keyboard("{ArrowLeft}");
    expect(row("Plan")).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("treeitem", { name: "Budget" })).not.toBeInTheDocument();
    await user.keyboard("{End}");
    expect(row("Diary")).toHaveFocus();
    await user.keyboard("{Home}");
    expect(row("Engineering")).toHaveFocus();
  });

  it("finds a row by the letters that are typed", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Engineering").focus());
    await user.keyboard("n");
    expect(row("Notes")).toHaveFocus();
    await user.keyboard("o");
    expect(row("Notes")).toHaveFocus();
  });

  it("opens the page on Enter, and on a click", async () => {
    const { user, router } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(router.state.location.pathname).toBe(addressOf(family[3] ?? aNode(4))),
    );
    // The address changes first, and the row follows when the page has been opened.
    await waitFor(() => expect(row("Notes")).toHaveAttribute("aria-current", "page"));
    await user.click(within(row("Diary")).getByRole("link"));
    await waitFor(() => expect(row("Diary")).toHaveAttribute("aria-current", "page"));
    expect(row("Notes")).not.toHaveAttribute("aria-current");
  });

  it("opens what the page on screen is in, and marks its row", async () => {
    await openTree({ pages: family, at: addressOf(family[2] ?? aNode(3)) });
    expect(await screen.findByRole("treeitem", { name: "Flights" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(row("Plan")).toHaveAttribute("aria-expanded", "true");
    expect(row("Budget")).toHaveAttribute("aria-expanded", "true");
  });

  it("keeps a closed space closed when the app is opened again", async () => {
    const first = await openTree({ pages: family });
    await first.user.click(row("Engineering"));
    expect(rowNames()).toEqual(["Engineering", "Private", "Diary"]);
    first.unmount();
    await openTree({ pages: family });
    expect(rowNames()).toEqual(["Engineering", "Private", "Diary"]);
  });

  it("lists what was shared by title, under a heading of its own", async () => {
    await openTree({
      pages: [aDetached(1, { title: "pears" }), aDetached(2, { title: "Apples" })],
      spaces: [],
      me: { workspaces: [aWorkspace({ role: "guest" })] },
    });
    expect(rowNames()).toEqual(["Shared with me", "Apples", "pears"]);
    expect(screen.queryByRole("button", { name: "New page" })).not.toBeInTheDocument();
  });
});

describe("a long tree", () => {
  const many = manyNodes(10_000, 10_000);

  it("has at most 60 rows in the document, also at its end", async () => {
    const { user, tree } = await openTree({ pages: many });
    showRows(tree, 30);
    const drawn = () => screen.getAllByRole("treeitem");
    expect(drawn().length).toBeLessThanOrEqual(60);
    expect(drawn().length).toBeGreaterThanOrEqual(30);

    act(() => row("Engineering").focus());
    await user.keyboard("{End}");
    expect(row("Private")).toHaveFocus();
    expect(drawn().length).toBeLessThanOrEqual(60);
    expect(row("Page 10000")).toBeInTheDocument();

    await user.keyboard("{Home}");
    expect(row("Engineering")).toHaveFocus();
    expect(drawn().length).toBeLessThanOrEqual(60);
    expect(tree.style.height).toBe(`${(10_000 + 4) * 30}px`);
  });

  it("keeps the row with focus in the document when it is scrolled away", async () => {
    const { tree } = await openTree({ pages: many });
    showRows(tree, 30);
    act(() => row("Page 3").focus());
    const scroller = tree.parentElement;
    act(() => scroller?.scrollTo({ top: 5000 * 30 }));
    expect(row("Page 3")).toHaveFocus();
    expect(screen.getAllByRole("treeitem").length).toBeLessThanOrEqual(60);
    expect(screen.queryByRole("treeitem", { name: "Page 4" })).not.toBeInTheDocument();
  });

  it("draws more than 60 rows only in a window that shows more", async () => {
    const { tree } = await openTree({ pages: many });
    showRows(tree, 80);
    expect(screen.getAllByRole("treeitem").length).toBeGreaterThanOrEqual(80);
    expect(screen.getAllByRole("treeitem").length).toBeLessThanOrEqual(82);
  });
});

describe("what others change", () => {
  it("shows a new title, a new page and a removed one without a reload", async () => {
    const { say } = await openTree({
      pages: family,
      more: {
        [`GET ${P}`]: () =>
          listOf([aNode(4, { title: "Minutes" }), aNode(6, { title: "Recipes" })]),
      },
    });
    say({ type: "pages_changed", page_ids: [page(4), page(6)] });
    expect(await screen.findByRole("treeitem", { name: "Minutes" })).toBeInTheDocument();
    expect(rowNames()).toEqual(["Engineering", "Plan", "Minutes", "Recipes", "Private", "Diary"]);

    act(() => say({ type: "pages_removed", page_ids: [page(1)] }));
    expect(rowNames()).toEqual(["Engineering", "Minutes", "Recipes", "Private", "Diary"]);
  });

  it("takes a space away with its pages when the reader may no longer open it", async () => {
    const { say, api } = await openTree({ pages: family });
    api.mock({
      [`GET ${W}/tree`]: () => aPart(family.filter(({ space_id }) => space_id === mine.id)),
      [`GET ${W}/spaces`]: () => listOf([mine]),
    });
    say({ type: "access_changed" });
    await waitFor(() => expect(rowNames()).toEqual(["Private", "Diary"]));
    expect(api.calls(`GET ${W}/spaces`)).toHaveLength(2);
  });

  it("asks who the person is now when access changed, and shows what their new role may do", async () => {
    const { say, api } = await openTree({ pages: family });
    expect(screen.getByRole("link", { name: "Settings and members" })).toBeInTheDocument();
    const asked = api.calls("GET /api/session").length;
    api.mock({
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "guest" })] }),
    });
    say({ type: "access_changed" });
    expect(await screen.findByRole("link", { name: "Settings" })).toBeInTheDocument();
    expect(api.calls("GET /api/session")).toHaveLength(asked + 1);
  });

  it("keeps focus in the tree when the page that had it is removed", async () => {
    const { say } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    act(() => say({ type: "pages_removed", page_ids: [page(4)] }));
    expect(screen.getAllByRole("treeitem")).toContain(document.activeElement);
  });
});

describe("before there is a tree", () => {
  it("says that the pages are loading until the socket is ready and the tree is read", async () => {
    const answer = held<ReturnType<typeof aPart>>();
    const opened = openTree({ pages: [], more: { [`GET ${W}/tree`]: () => answer.promise } });
    expect(await screen.findByRole("status", { name: "Loading pages" })).toBeInTheDocument();
    answer.release(aPart(family));
    await opened;
    expect(screen.queryByRole("status", { name: "Loading pages" })).not.toBeInTheDocument();
  });

  it("says so when the pages cannot be loaded, and tries again when asked", async () => {
    let fails = true;
    const opened = openTree({
      pages: [],
      more: {
        [`GET ${W}/tree`]: () => {
          if (fails) throw new Error("no network");
          return aPart(family);
        },
      },
    });
    const retry = await screen.findByRole("button", { name: "Try now" });
    expect(screen.getByText(/could not be loaded/)).toBeInTheDocument();
    fails = false;
    fireEvent.click(retry);
    await opened;
    expect(rowNames()).toContain("Plan");
  });

  it("says how to start when there are no pages yet", async () => {
    await openTree({ pages: [] });
    // Each place says what comes of a page there: nobody new has read anything before.
    expect(screen.getByText("No pages yet. Only you see them.")).toBeInTheDocument();
    expect(
      screen.getByText(
        "“New page” starts a page in Private. To start one in a space, point at the space and press its +.",
      ),
    ).toBeInTheDocument();
    expect(rowNames()).toEqual(["Engineering", "Private"]);
  });
});

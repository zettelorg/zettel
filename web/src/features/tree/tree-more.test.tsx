import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { hasTabs } from "@/lib/desktop";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { apiFailure } from "@/test/api-mock";
import { setMediaQuery } from "@/test/dom";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { atTop } from "@/test/pages";
import { aWorkspace } from "@/test/people";
import { addressOf } from "@/test/workspace";

import { aChild, aDetached, aNode } from "./testing";
import { aPage, engineering, mine, openApp, openTree, P, row, rowNames, W } from "./view-testing";

// The desktop app is around the page when a test says so: only `lib/desktop.ts` knows how it is asked.
vi.mock(import("@/lib/desktop"), async (real) => {
  const desktop = await real();
  return { ...desktop, hasTabs: vi.fn(desktop.hasTabs) };
});
afterEach(() => {
  vi.mocked(hasTabs).mockReturnValue(true);
  vi.restoreAllMocks();
});

const page = (n: number) => testId("PageId", n);

// Engineering: Plan (1) > Budget (2); Notes (4, view only). Private: Diary (5).
const family = [
  aNode(1, { title: "Plan" }),
  aChild(2, 1, { title: "Budget" }),
  aNode(4, { title: "Notes", level: "view" }),
  aNode(5, { title: "Diary", ...atTop(mine.id) }),
];

describe("the buttons of a row", () => {
  it("are in the document only for the row that is pointed at or focused", async () => {
    const { user } = await openTree({ pages: family });
    const buttons = () => screen.queryAllByRole("button", { name: /^(More for|New page in) / });
    // The row Tab stops on has its own, for whoever comes by keyboard.
    expect(buttons().map((button) => button.getAttribute("aria-label"))).toEqual([
      "More for Engineering",
      "New page in Engineering",
    ]);
    await user.hover(row("Plan"));
    expect(within(row("Plan")).getByRole("button", { name: "More for Plan" })).toBeInTheDocument();
    expect(
      within(row("Plan")).getByRole("button", { name: "New page in Plan" }),
    ).toBeInTheDocument();
    await user.hover(row("Diary"));
    expect(within(row("Plan")).queryByRole("button")).not.toBeInTheDocument();
  });

  it("offers a reader who may not change the page only its link", async () => {
    const { user } = await openTree({ pages: family });
    await user.hover(row("Notes"));
    expect(
      within(row("Notes")).queryByRole("button", { name: /New page/ }),
    ).not.toBeInTheDocument();
    act(() => row("Notes").focus());
    await user.keyboard("{F2}");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    fireEvent.contextMenu(row("Notes"));
    const items = await screen.findAllByRole("menuitem");
    expect(items.map((item) => item.textContent)).toEqual([
      "Open in new tab",
      "Copy link",
      "Share…",
    ]);
  });

  it("offers a guest no way to see who a page is shared with", async () => {
    await openTree({
      pages: [aDetached(7, { title: "From Ana", level: "view" })],
      spaces: [],
      me: { workspaces: [aWorkspace({ role: "guest" })] },
    });
    fireEvent.contextMenu(row("From Ana"));
    const items = await screen.findAllByRole("menuitem");
    expect(items.map((item) => item.textContent)).toEqual(["Open in new tab", "Copy link"]);
  });
});

describe("a page in a tab of its own", () => {
  const open = async () => {
    const app = await openTree({ pages: family });
    fireEvent.contextMenu(row("Notes"));
    return app;
  };
  const notes = addressOf(aNode(4, { title: "Notes" }));

  it("is what the menu opens in a browser, at the whole address of the page", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    const { user } = await open();
    await user.click(await screen.findByRole("menuitem", { name: "Open in new tab" }));
    expect(opened).toHaveBeenCalledWith(
      `${window.location.origin}${notes}`,
      "_blank",
      "noopener,noreferrer",
    );
  });

  it("is this window where there are no tabs, in the desktop app, and the menu says so", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    vi.mocked(hasTabs).mockReturnValue(false);
    const { user, router } = await open();
    expect(screen.queryByRole("menuitem", { name: "Open in new tab" })).not.toBeInTheDocument();
    await user.click(await screen.findByRole("menuitem", { name: "Open" }));
    await waitFor(() => expect(router.state.location.pathname).toBe(notes));
    expect(opened).not.toHaveBeenCalled();
  });
});

describe("the menu of a page", () => {
  it("copies the page with what is below it, and says what was left out", async () => {
    const copy = aNode(8, { title: "Plan (copy)" });
    const { user, api } = await openTree({
      pages: family,
      more: {
        [`POST ${P}/{page_id}/duplicate`]: () => ({ ...aPage(copy), skipped_restricted: 2 }),
      },
    });
    fireEvent.contextMenu(row("Plan"));
    await user.click(await screen.findByRole("menuitem", { name: "Duplicate" }));
    expect(await screen.findByRole("treeitem", { name: "Plan (copy)" })).toBeInTheDocument();
    expect(api.calls(`POST ${P}/{page_id}/duplicate`)[0]).toMatchObject({
      path: { page_id: page(1) },
      body: { subpages: "all" },
    });
    expect(
      await screen.findByText("2 restricted pages inside it were left out of the copy."),
    ).toBeInTheDocument();
  });

  it("opens the dialog that says who the page is shared with", async () => {
    const plan = family[0] ?? aNode(1);
    const { user, api } = await openTree({
      pages: family,
      more: {
        [`GET ${P}/{page_id}`]: () => aPage(plan),
        [`GET ${P}/{page_id}/access`]: () => ({
          mode: "inherited",
          mine: { level: "full", source: { from: "here" } },
          entries: [],
        }),
        [`GET ${P}/{page_id}/guest-invites`]: () => listOf([]),
        [`GET ${W}/members`]: () => listOf([]),
        [`GET ${W}/groups`]: () => listOf([]),
      },
    });
    fireEvent.contextMenu(row("Plan"));
    await user.click(await screen.findByRole("menuitem", { name: "Share…" }));
    expect(await screen.findByRole("dialog", { name: "Share “Plan”" })).toBeInTheDocument();
    expect(api.calls(`GET ${P}/{page_id}/access`)[0]?.path).toMatchObject({ page_id: page(1) });
  });

  it("is there for a space the reader may put pages in", async () => {
    const made = aNode(9, { title: "" });
    const { user, api } = await openTree({
      pages: family,
      more: { [`POST ${P}`]: () => aPage(made) },
    });
    fireEvent.contextMenu(row("Engineering"));
    await user.click(await screen.findByRole("menuitem", { name: "New page" }));
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
    expect(api.calls(`POST ${P}`)[0]?.body).toMatchObject({
      space_id: engineering.id,
      position: "last",
    });
  });
});

describe("“Move to…”", () => {
  it("does not take a page the reader may not change as a place", async () => {
    const { user, api } = await openTree({ pages: family });
    fireEvent.contextMenu(row("Diary"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const places = await screen.findByRole("tree", { name: "Where to" });
    const notes = within(places).getByRole("treeitem", { name: "Notes" });
    expect(notes).toHaveAttribute("aria-disabled", "true");
    await user.click(notes);
    act(() => notes.focus());
    await user.keyboard("{Enter}");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(0);
  });

  it("says that only the person will open a page that goes to their private space", async () => {
    const { user } = await openTree({
      pages: family,
      more: {
        [`POST ${P}/{page_id}/move`]: ({ body }) =>
          body.access_change === "ask"
            ? apiFailure("access_would_change")
            : aPage(aNode(1, { title: "Plan", ...atTop(mine.id) })),
      },
    });
    fireEvent.contextMenu(row("Plan"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const places = await screen.findByRole("tree", { name: "Where to" });
    await user.click(within(places).getByRole("treeitem", { name: "Private" }));
    const question = await screen.findByRole("alertdialog", {
      name: "Move “Plan” to your private space?",
    });
    // Whoever the page itself is shared with comes along: the tree does not know who that is.
    expect(question).toHaveTextContent(
      "Only you and the people this page is shared with separately will be able to open it.",
    );
    await user.click(within(question).getByRole("button", { name: "Move" }));
    await waitFor(() =>
      expect(rowNames()).toEqual(["Engineering", "Notes", "Private", "Plan", "Diary"]),
    );
  });
});

describe("on a narrow screen", () => {
  it("keeps which rows are open while the sidebar is away", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const { user } = await openApp({ pages: family });
    await user.click(await screen.findByRole("button", { name: "Open sidebar" }));
    act(() => row("Plan").focus());
    await user.keyboard("{ArrowRight}");
    expect(rowNames()).toContain("Budget");

    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("tree")).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    expect(await screen.findByRole("treeitem", { name: "Budget" })).toBeInTheDocument();
    expect(row("Plan")).toHaveAttribute("tabindex", "0");
  });
});

describe("when the workspace is over for the person", () => {
  it.each([
    [4403, "You are no longer a member of Family."],
    [4404, "Family was deleted."],
  ])("says so on %i, and asks the server where they belong now", async (code, words) => {
    const { socket, api } = await openTree({ pages: family });
    const asked = api.calls("GET /api/session").length;
    act(() => socket.drop(code));
    expect(await screen.findByRole("heading", { name: words, hidden: true })).toBeInTheDocument();
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(asked));
  });
});

describe("when the session has ended somewhere else", () => {
  it("asks to sign in again at once, also while the server cannot be asked who is signed in", async () => {
    const { socket, api } = await openTree({ pages: family });
    api.mock({ "GET /api/session": () => apiFailure("unavailable") });
    act(() => socket.drop(4401));
    expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeInTheDocument();
    // The page stays as it was, under the dialog.
    expect(screen.getByRole("treeitem", { name: "Plan", hidden: true })).toBeInTheDocument();
  });
});

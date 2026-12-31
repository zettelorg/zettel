import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { hasTabs } from "@/lib/desktop";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { aWorkspace } from "@/test/people";
import { addressOf, openApp, P, W } from "@/test/workspace";

import { openTitles } from "./open-titles";
import {
  acks,
  backup,
  group,
  highlighted,
  openSwitcher,
  options,
  packing,
  pageOf,
  pages,
  visit,
} from "./screen-testing";
import { fakeTitleIndex, noTitleIndex } from "./testing";

vi.mock(import("./open-titles"));
// The desktop app is around the page when a test says so: only `lib/desktop.ts` knows how it is asked.
vi.mock(import("@/lib/desktop"), async (real) => {
  const desktop = await real();
  return { ...desktop, hasTabs: vi.fn(desktop.hasTabs) };
});

beforeEach(() => {
  vi.mocked(openTitles).mockImplementation(fakeTitleIndex);
});

describe("the quick switcher, opened", () => {
  it("lists the recent pages with the time, then the other favourites, without a request", async () => {
    const app = await openApp({
      pages,
      more: {
        [`GET ${W}/recent`]: () => listOf([visit(backup, 0), visit(acks, 3)]),
        [`GET ${W}/favorites`]: () =>
          listOf([
            { page_id: acks.id, position: aNode(1).sort_key ?? never() },
            { page_id: packing.id, position: aNode(2).sort_key ?? never() },
          ]),
      },
    });
    await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
    await waitFor(() => expect(app.queryClient.isFetching()).toBe(0));
    await waitFor(() => expect(app.api.calls(`GET ${W}/recent`)).toHaveLength(1));
    // Every route the workspace may ask. A request to any other fails the test by itself.
    const asked = () =>
      (["/api/session", `${W}/tree`, `${W}/spaces`, `${W}/favorites`, `${W}/recent`, P] as const)
        .map((route) => app.api.calls(`GET ${route}`).length)
        .join();
    const before = asked();

    await app.user.keyboard("{Control>}k{/Control}");
    await screen.findByRole("combobox", { name: "Find a page" });
    const recent = within(group("Recent")).getAllByRole("option");
    expect(recent.map((option) => option.textContent)).toEqual([
      "🌱Backup and restoreEngineeringjust now",
      "Save acknowledgementsEngineering / Architecture3 days ago",
    ]);
    expect(within(group("Favourites")).getAllByRole("option")).toHaveLength(1);
    expect(within(group("Favourites")).getByRole("option")).toHaveTextContent("Packing list");
    expect(asked()).toBe(before);
  });

  it("opens from the sidebar too, and its key closes it again", async () => {
    const app = await openApp({ pages });
    await app.user.click(await screen.findByRole("button", { name: /^Search ?Ctrl K$/ }));
    const box = await screen.findByRole("combobox", { name: "Find a page" });
    await waitFor(() => expect(box).toHaveFocus());
    await app.user.keyboard("{Control>}k{/Control}");
    await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
  });

  it("says what it is for when there is nothing to list yet", async () => {
    await openSwitcher();
    expect(screen.getByText(/Pages you open and your favourites are listed here/)).toBeVisible();
    expect(options()).toEqual([]);
  });
});

function never(): never {
  throw new Error("a page of the test has no position");
}

describe("typing in the switcher", () => {
  it("shows a long title from its match on, and still names it whole", async () => {
    const long = "Minutes of the quarterly meeting of the allotment society about water pipes";
    const { user } = await openSwitcher({ pages: [aNode(7, { title: long })] });
    await user.keyboard("pipes");
    const option = await screen.findByRole("option", { name: new RegExp(`^${long}`) });
    expect(option.querySelector("mark")).toHaveTextContent("pipes");
    expect(option.querySelector("mark")?.parentElement).toHaveTextContent("…about water pipes");
  });

  it("marks what the index found, and names only what the reader can open as the place", async () => {
    const { user } = await openSwitcher();
    await user.keyboard("ack");
    const found = within(await screen.findByRole("group", { name: "Pages" })).getAllByRole(
      "option",
    );
    expect(found.map((option) => option.textContent)).toEqual([
      "Save acknowledgementsEngineering / Architecture",
      "🌱Backup and restoreEngineering",
      "Packing listPrivate",
    ]);
    expect(found.map((option) => option.querySelector("mark")?.textContent)).toEqual([
      "ack",
      "ack",
      "ack",
    ]);

    await user.keyboard("{Control>}a{/Control}shared");
    const option = await screen.findByRole("option", { name: /Shared plan/ });
    // The page above it is hidden from the reader, and so is its space.
    expect(option).toHaveTextContent("Shared planShared with me");
  });

  it("opens the highlighted page with Enter, and closes", async () => {
    const { user, router } = await openSwitcher();
    await user.keyboard("pack");
    await screen.findByRole("option", { name: /Packing list/ });
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("highlights the first row after each key, and moves with the arrows", async () => {
    const { user, router } = await openSwitcher();
    await user.keyboard("ack");
    await waitFor(() => expect(highlighted()).toContain("Save acknowledgements"));
    await user.keyboard("{ArrowDown}");
    expect(highlighted()).toContain("Backup and restore");
    // Another key is another question: its best answer is the one to open.
    await user.keyboard("{Backspace}");
    await waitFor(() => expect(highlighted()).toContain("Save acknowledgements"));
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
  });

  it("opens a row that is clicked", async () => {
    const { user, router } = await openSwitcher();
    await user.keyboard("backup");
    await user.click(await screen.findByRole("option", { name: /Backup and restore/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(backup)));
  });

  it("is a link, so that the browser can open a row in a tab of its own", async () => {
    await (await openSwitcher()).user.keyboard("backup");
    const option = await screen.findByRole("option", { name: /Backup and restore/ });
    expect(option).toHaveAttribute("href", addressOf(backup));
  });

  it("opens in a new tab with Ctrl and Enter, and copies the link with Ctrl and L", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    const { user } = await openSwitcher();
    const copied = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await user.keyboard("pack");
    await screen.findByRole("option", { name: /Packing list/ });
    await user.keyboard("{Control>}l{/Control}");
    expect(copied).toHaveBeenCalledWith(`${window.location.origin}${addressOf(packing)}`);
    expect(await screen.findByText("Link copied")).toBeInTheDocument();
    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(opened).toHaveBeenCalledWith(addressOf(packing), "_blank", "noopener,noreferrer");
  });

  it("opens the page in this window with Ctrl and Enter where there are no tabs, in the desktop app", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    const { user, router } = await openSwitcher();
    await user.keyboard("pack");
    await screen.findByRole("option", { name: /Packing list/ });
    vi.mocked(hasTabs).mockReturnValue(false);
    await user.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
    expect(opened).not.toHaveBeenCalled();
    vi.mocked(hasTabs).mockReturnValue(true);
  });

  it("empties the box with the first Escape, and closes with the second", async () => {
    const { user, box } = await openSwitcher();
    await user.keyboard("pack");
    await user.keyboard("{Escape}");
    expect(box).toHaveValue("");
    expect(box).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
  });

  it("starts empty the next time", async () => {
    const { user } = await openSwitcher();
    await user.keyboard("pack{Escape}{Escape}");
    await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
    await user.keyboard("{Control>}k{/Control}");
    expect(await screen.findByRole("combobox", { name: "Find a page" })).toHaveValue("");
  });

  it("leaves Enter to the input method while a word is being composed", async () => {
    const { user, box, router } = await openSwitcher();
    await user.keyboard("pack");
    await screen.findByRole("option", { name: /Packing list/ });
    fireEvent.compositionStart(box);
    fireEvent.keyDown(box, { key: "Enter", isComposing: true, keyCode: 229, which: 229 });
    expect(router.state.location.pathname).toBe("/w/family");
    expect(box).toBeInTheDocument();
  });
});

describe("actions in the switcher", () => {
  it("lists the ones the words match, after the pages", async () => {
    const { user } = await openSwitcher({
      pages: [...pages, aNode(6, { title: "Trash day" })],
    });
    await user.keyboard("trash");
    await screen.findByRole("group", { name: "Actions" });
    expect(options()).toEqual(["Trash dayEngineering", "Trash"]);
  });

  it("shows only actions after a >, and runs the chosen one", async () => {
    const { user, router } = await openSwitcher({
      more: { [`GET ${W}/trash`]: () => ({ items: [], next: null }) },
    });
    await user.keyboard(">");
    await screen.findByRole("group", { name: "Actions" });
    expect(options()).toEqual([
      "New page in Private",
      "Home",
      "Settings",
      "Trash",
      "Your account",
      "Dark theme",
      "Sign out",
    ]);
    await user.keyboard("tr{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family/trash"));
  });

  it("leads an admin to the invites, and offers that to nobody else", async () => {
    const { user, router } = await openSwitcher({
      me: { workspaces: [aWorkspace({ role: "admin" })] },
    });
    await user.keyboard("> invite");
    await screen.findByRole("option", { name: "Invite people" });
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family/settings/invites"));
  });

  it("switches the theme", async () => {
    const { user } = await openSwitcher();
    await user.keyboard("> dark theme");
    await screen.findByRole("option", { name: "Dark theme" });
    await user.keyboard("{Enter}");
    await waitFor(() => expect(document.documentElement.dataset["theme"]).toBe("dark"));
  });

  it("makes a page for words after a >, and never for Enter among titles", async () => {
    const { user, api, router } = await openSwitcher({
      more: { [`POST ${P}`]: () => ({ ...pageOf(aNode(9, { title: "" })) }) },
    });
    // Among titles the action is listed, and Enter leaves it alone: also for the name of its place.
    for (const words of ["new page", "private", "add"]) {
      await user.keyboard(`{Control>}a{/Control}${words}`);
      await screen.findByRole("option", { name: `New page “${words}” in Private` });
      await user.keyboard("{Enter}{Enter}");
    }
    // After a > alone the list is all actions, and none was asked for yet.
    await user.keyboard("{Control>}a{/Control}>");
    await screen.findByRole("option", { name: "New page in Private" });
    expect(highlighted()).toBe("");
    await user.keyboard("{Enter}");
    expect(api.calls(`POST ${P}`)).toHaveLength(0);
    expect(router.state.location.pathname).toBe("/w/family");

    await user.keyboard(" new");
    await waitFor(() => expect(highlighted()).toBe("New page in Private"));
    await user.keyboard("{Enter}");
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
  });
});

describe("a text that finds nothing", () => {
  it("keeps the last rows dimmed, where Enter does nothing, and then says so", async () => {
    const { user, router } = await openSwitcher();
    await user.keyboard("pack");
    const option = await screen.findByRole("option", { name: /Packing list/ });
    await user.keyboard("x");
    await waitFor(() => expect(option).toHaveAttribute("aria-disabled", "true"));
    expect(options()).toEqual(["Packing listPrivate"]);
    await user.keyboard("{Enter}");
    expect(router.state.location.pathname).toBe("/w/family");
    expect(screen.getByRole("combobox")).toBeInTheDocument();

    expect(await screen.findByText("Nothing found for “packx”.")).toBeVisible();
    expect(options()).toEqual([]);
  });

  it("is over with the next key that finds something", async () => {
    const { user } = await openSwitcher();
    await user.keyboard("packx");
    await screen.findByText("Nothing found for “packx”.");
    await user.keyboard("{Backspace}");
    const option = await screen.findByRole("option", { name: /Packing list/ });
    expect(option).not.toHaveAttribute("aria-disabled", "true");
    // A screen reader is told a moment later than the eye.
    await waitFor(() => expect(screen.queryByText(/Nothing found/)).not.toBeInTheDocument());
  });
});

describe("a page that is taken away while the switcher is open", () => {
  it("leaves the list at once, and the highlight stays on its page", async () => {
    const { user, say, api } = await openSwitcher();
    await user.keyboard("ack");
    await screen.findByRole("option", { name: /Packing list/ });
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(highlighted()).toContain("Packing list");
    say({ type: "pages_removed", page_ids: [backup.id] });
    await waitFor(() => expect(options()).toHaveLength(2));
    expect(options()).toEqual([
      "Save acknowledgementsEngineering / Architecture",
      "Packing listPrivate",
    ]);
    await waitFor(() => expect(highlighted()).toContain("Packing list"));
    expect(api.calls(`GET ${P}`)).toHaveLength(0);
  });

  it("is not found any more", async () => {
    const { user, say } = await openSwitcher();
    say({ type: "pages_removed", page_ids: [packing.id] });
    await user.keyboard("list");
    expect(await screen.findByText("Nothing found for “list”.")).toBeVisible();
  });
});

describe("what a screen reader hears", () => {
  it("is one sentence after the typing has rested", async () => {
    const { user } = await openSwitcher();
    const status = () => screen.getByRole("status");
    await user.keyboard("ack");
    expect(status()).toBeEmptyDOMElement();
    await waitFor(() => expect(status()).toHaveTextContent("3 pages"));
  });
});

describe("in a browser that cannot run the index of titles", () => {
  it("lists recent pages and favourites, and says that titles cannot be searched", async () => {
    vi.mocked(openTitles).mockImplementation(noTitleIndex);
    const { user } = await openSwitcher({
      more: { [`GET ${W}/recent`]: () => listOf([visit(backup, 1)]) },
    });
    expect(options()).toEqual(["🌱Backup and restoreEngineeringyesterday"]);
    await user.keyboard("pack");
    expect(await screen.findByText(/Titles cannot be searched in this browser/)).toBeVisible();
  });
});

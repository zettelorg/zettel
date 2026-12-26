import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { PageNode, RecentPage } from "@/api/types";
import { daysFromNow, testId } from "@/test/ids";
import { aChild, aDetached, aNode } from "@/test/pages";
import {
  addressOf,
  engineering as engineeringSpace,
  openApp,
  P,
  W,
  type Opening,
} from "@/test/workspace";

import { openTitles } from "./open-titles";
import { fakeTitleIndex, noTitleIndex, slowTitleIndex } from "./testing";

vi.mock(import("./open-titles"));

beforeEach(() => {
  vi.mocked(openTitles).mockImplementation(fakeTitleIndex);
});

const architecture = aNode(1, { title: "Architecture" });
const acks = aChild(2, 1, { title: "Save acknowledgements" });
const backup = aNode(3, { title: "Backup and restore", icon: "🌱" });
const packing = aNode(4, { title: "Packing list", space_id: testId("SpaceId", 2) });
const shared = aDetached(5, { title: "Shared plan" });
const pages = [architecture, acks, backup, packing, shared];

const visit = (page: PageNode, daysAgo: number): RecentPage => ({
  page_id: page.id,
  visited_at: daysFromNow(-daysAgo),
  score_milli: 1000,
});

/** Opens the workspace, waits for its pages, and opens the switcher with its key. */
async function openSwitcher(opening: Partial<Opening> = {}) {
  const app = await openApp({ pages, ...opening });
  await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
  await waitFor(() => expect(app.api.calls(`GET ${W}/tree`)).not.toHaveLength(0));
  // The answers of the first questions are on their way: let them land before anything is counted.
  await waitFor(() => expect(app.queryClient.isFetching()).toBe(0));
  await app.user.keyboard("{Control>}k{/Control}");
  const box = await screen.findByRole("combobox", { name: "Find a page" });
  await waitFor(() => expect(box).toHaveFocus());
  return { ...app, box };
}

/** What is listed, but for the entry that makes a page of the text, which is always the last. */
const options = () =>
  screen
    .queryAllByRole("option")
    .map((option) => option.textContent)
    .filter((text) => !text.startsWith("New page “"));
const highlighted = () =>
  document.querySelector("[role=option][aria-selected=true]")?.textContent ?? "";
const group = (name: string) => screen.getByRole("group", { name });

describe("the quick switcher, opened", () => {
  it("lists the recent pages with the time, then the other favourites, without a request", async () => {
    const app = await openApp({
      pages,
      more: {
        [`GET ${W}/recent`]: () => [visit(backup, 0), visit(acks, 3)],
        [`GET ${W}/favorites`]: () => [
          { page_id: acks.id, position: aNode(1).position ?? never() },
          { page_id: packing.id, position: aNode(2).position ?? never() },
        ],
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
    expect(opened).toHaveBeenCalledWith(addressOf(packing), "_blank", "noopener");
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
      more: { [`GET ${W}/trash`]: () => ({ pages: [], next: null }) },
    });
    await user.keyboard(">");
    await screen.findByRole("group", { name: "Actions" });
    expect(options()).toEqual([
      "New page",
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

  it("switches the theme", async () => {
    const { user } = await openSwitcher();
    await user.keyboard("dark theme");
    await screen.findByRole("option", { name: "Dark theme" });
    await user.keyboard("{Enter}");
    await waitFor(() => expect(document.documentElement.dataset["theme"]).toBe("dark"));
  });

  it("makes a page", async () => {
    const { user, api } = await openSwitcher({
      more: { [`POST ${P}`]: () => ({ ...pageOf(aNode(9, { title: "" })) }) },
    });
    await user.keyboard("new page{Enter}");
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
  });
});

function pageOf(node: PageNode) {
  return {
    node,
    state: { state: "live" } as const,
    created_by: null,
    created_at: node.updated_at,
  };
}

describe("a page that is not there yet", () => {
  it("is made from the last entry, called what was typed", async () => {
    const { user, api } = await openSwitcher({
      more: { [`POST ${P}`]: ({ body }) => pageOf(aNode(9, { title: body.title })) },
    });
    await user.keyboard("pack");
    const entry = await screen.findByRole("option", { name: "New page “pack”" });
    expect(screen.getAllByRole("option").at(-1)).toBe(entry);
    // The page that was found is the one Enter opens: the entry is an offer, not the answer.
    expect(highlighted()).toContain("Packing list");

    await user.keyboard("ing for the sea");
    expect(await screen.findByText("Nothing found for “packing for the sea”.")).toBeVisible();
    await waitFor(() => expect(highlighted()).toBe("New page “packing for the sea”"));
    await user.keyboard("{Enter}");
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
    expect(api.calls(`POST ${P}`)[0]?.body).toMatchObject({ title: "packing for the sea" });
  });

  it("is not offered to a reader who may write nowhere", async () => {
    const { user } = await openSwitcher({
      spaces: [{ ...engineeringSpace, level: "view" }],
    });
    await user.keyboard("pack");
    await screen.findByRole("option", { name: /Packing list/ });
    expect(screen.queryByRole("option", { name: /^New page/ })).not.toBeInTheDocument();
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
    expect(screen.queryByText(/Nothing found/)).not.toBeInTheDocument();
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

  it("leaves the dimmed rows too", async () => {
    const { user, say } = await openSwitcher();
    await user.keyboard("ack");
    await screen.findByRole("option", { name: /Packing list/ });
    await user.keyboard("x");
    await waitFor(() =>
      expect(screen.getAllByRole("option")[0]).toHaveAttribute("aria-disabled", "true"),
    );
    say({ type: "pages_removed", page_ids: [backup.id, packing.id] });
    await waitFor(() =>
      expect(options()).toEqual(["Save acknowledgementsEngineering / Architecture"]),
    );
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
      more: { [`GET ${W}/recent`]: () => [visit(backup, 1)] },
    });
    expect(options()).toEqual(["🌱Backup and restoreEngineeringyesterday"]);
    await user.keyboard("pack");
    expect(await screen.findByText(/Titles cannot be searched in this browser/)).toBeVisible();
  });
});

describe("Enter, when the matcher is slower than the person", () => {
  it("opens the page that was typed, not a row that was listed before", async () => {
    const slow = slowTitleIndex();
    vi.mocked(openTitles).mockImplementation(slow.open);
    const { user, router, box } = await openSwitcher({
      more: { [`GET ${W}/recent`]: () => [visit(backup, 1)] },
    });
    expect(highlighted()).toContain("Backup and restore");
    slow.hold();
    // The text and Enter in one burst: no answer has come when Enter is pressed.
    await user.keyboard("packing{Enter}");
    expect(options()).toEqual(["🌱Backup and restoreEngineeringyesterday"]);
    expect(highlighted()).toBe("");
    expect(router.state.location.pathname).toBe("/w/family");
    expect(box).toBeInTheDocument();

    act(() => slow.release());
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
  });

  it("opens nothing when the answer finds nothing", async () => {
    const slow = slowTitleIndex();
    vi.mocked(openTitles).mockImplementation(slow.open);
    const { user, router } = await openSwitcher({
      more: { [`GET ${W}/recent`]: () => [visit(backup, 1)] },
    });
    slow.hold();
    await user.keyboard("zzz{Enter}");
    act(() => slow.release());
    expect(await screen.findByText("Nothing found for “zzz”.")).toBeVisible();
    expect(router.state.location.pathname).toBe("/w/family");
  });
});

describe("the selection, when the lists change under it", () => {
  it("stays on its page when the server's recent pages arrive after a start from the copy", async () => {
    let recent = [visit(packing, 1)];
    const { say, queryClient, user, router } = await openSwitcher({
      more: { [`GET ${W}/recent`]: () => recent },
    });
    expect(highlighted()).toContain("Packing list");
    // The list is asked for again, and another page is first in it now.
    recent = [visit(backup, 0), visit(packing, 1)];
    say({ type: "resync" });
    await waitFor(() => expect(options()).toHaveLength(2));
    await waitFor(() => expect(queryClient.isFetching()).toBe(0));
    expect(highlighted()).toContain("Packing list");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
  });

  it("stays on its page when somebody else renames a page that then matches better", async () => {
    const { user, say, api } = await openSwitcher();
    await user.keyboard("pack");
    await waitFor(() => expect(highlighted()).toContain("Packing list"));
    // A colleague's page gets a title that is found too, and is listed above.
    api.mock({ [`GET ${P}`]: () => [{ ...architecture, title: "Pack of cards" }] });
    say({ type: "pages_changed", page_ids: [architecture.id] });
    await waitFor(() => expect(options()).toHaveLength(2));
    expect(options()[0]).toContain("Pack of cards");
    expect(highlighted()).toContain("Packing list");
  });
});

describe("rows of a text that finds nothing", () => {
  it("are not opened by Ctrl and Enter either, nor by a click", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    const { user, router } = await openSwitcher();
    await user.keyboard("pack");
    const option = await screen.findByRole("option", { name: /Packing list/ });
    await user.keyboard("x");
    await waitFor(() => expect(option).toHaveAttribute("aria-disabled", "true"));
    await user.keyboard("{Control>}{Enter}{/Control}");
    await user.click(option);
    expect(opened).not.toHaveBeenCalled();
    expect(router.state.location.pathname).toBe("/w/family");
  });
});

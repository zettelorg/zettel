import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { listenForSwitcherKey } from "@/lib/quick-open";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { addressOf, engineering as engineeringSpace, mine, openApp, P, W } from "@/test/workspace";

import { openTitles } from "./open-titles";
import {
  architecture,
  backup,
  highlighted,
  openSwitcher,
  options,
  packing,
  pageOf,
  pages,
  visit,
} from "./screen-testing";
import { fakeTitleIndex, slowTitleIndex } from "./testing";

vi.mock(import("./open-titles"));

beforeEach(() => {
  vi.mocked(openTitles).mockImplementation(fakeTitleIndex);
});

describe("a page that is not there yet", () => {
  it("is made from the last entry, called what was typed, and never by Enter alone", async () => {
    const { user, api } = await openSwitcher({
      more: { [`POST ${P}`]: ({ body }) => pageOf(aNode(9, { title: body.title })) },
    });
    await user.keyboard("pack");
    const entry = await screen.findByRole("option", { name: "New page “pack” in Private" });
    expect(screen.getAllByRole("option").at(-1)).toBe(entry);
    // The page that was found is the one Enter opens: the entry is an offer, not the answer.
    expect(highlighted()).toContain("Packing list");

    // No title has any of these words: one that had would be offered as a similar title.
    await user.keyboard("ets for the sea");
    expect(await screen.findByText("Nothing found for “packets for the sea”.")).toBeVisible();
    await screen.findByRole("option", { name: "New page “packets for the sea” in Private" });
    // No row is selected, and Enter makes nothing, however often it is pressed.
    expect(highlighted()).toBe("");
    await user.keyboard("{Enter}{Enter}");
    expect(api.calls(`POST ${P}`)).toHaveLength(0);

    await user.keyboard("{ArrowDown}");
    expect(highlighted()).toBe("New page “packets for the sea” in Private");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
    expect(api.calls(`POST ${P}`)[0]?.body).toMatchObject({
      title: "packets for the sea",
      space_id: mine.id,
    });
  });

  it("is offered inside the page that is open first, and the row says where", async () => {
    const { user, api } = await openSwitcher({
      at: addressOf(packing),
      more: { [`POST ${P}`]: ({ body }) => pageOf(aNode(9, { title: body.title })) },
    });
    await user.keyboard("socks");
    const here = await screen.findByRole("option", { name: "New page “socks” in “Packing list”" });
    const home = screen.getByRole("option", { name: "New page “socks” in Private" });
    expect(screen.getAllByRole("option").slice(-2)).toEqual([here, home]);
    await user.click(here);
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
    expect(api.calls(`POST ${P}`)[0]?.body).toMatchObject({
      title: "socks",
      parent_page_id: packing.id,
    });
  });

  it("is not offered inside a page that she may only read", async () => {
    const { user } = await openSwitcher({
      pages: [architecture, { ...packing, level: "view" }],
      at: addressOf(packing),
    });
    await user.keyboard("> new");
    await screen.findByRole("option", { name: "New page in Private" });
    expect(screen.queryByRole("option", { name: /Packing list/ })).not.toBeInTheDocument();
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

describe("Enter, when the matcher is slower than the person", () => {
  it("opens the page that was typed, not a row that was listed before", async () => {
    const slow = slowTitleIndex();
    vi.mocked(openTitles).mockImplementation(slow.open);
    const { user, router, box } = await openSwitcher({
      more: { [`GET ${W}/recent`]: () => listOf([visit(backup, 1)]) },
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
      more: { [`GET ${W}/recent`]: () => listOf([visit(backup, 1)]) },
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
      more: { [`GET ${W}/recent`]: () => listOf(recent) },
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
    api.mock({ [`GET ${P}`]: () => listOf([{ ...architecture, title: "Pack of cards" }]) });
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

describe("what was typed before the switcher was there, as on a first visit", () => {
  const press = (init: KeyboardEventInit) =>
    fireEvent.keyDown(document.body, { bubbles: true, ...init });
  /** The first code of the page hears the key and what follows. The switcher's is on its way. */
  function typeEarly(text: string) {
    const stop = listenForSwitcherKey(() => true);
    press({ key: "k", ctrlKey: true });
    for (const letter of text) press({ key: letter });
    return stop;
  }

  it("is in the box when it comes", async () => {
    const stop = typeEarly("pack");
    await openApp({ pages });
    expect(await screen.findByRole("combobox", { name: "Find a page" })).toHaveValue("pack");
    expect(await screen.findByRole("option", { name: /Packing list/ })).toBeInTheDocument();
    stop();
  });

  it("is opened by the Enter that followed it, once the titles are read", async () => {
    const stop = typeEarly("pack");
    press({ key: "Enter" });
    const { router } = await openApp({ pages });
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
    stop();
  });
});

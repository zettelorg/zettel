import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { SearchIndexInfo } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { daysFromNow } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { anaAs } from "../test-data";
import { sizeWords } from "./search";

const STATE = "GET /api/workspaces/{workspace_id}/search/state";
const path = "/w/family/settings/search";

const info = (changes: Partial<SearchIndexInfo> = {}): SearchIndexInfo => ({
  state: { index: "ready" },
  pages: 4321,
  pages_in_part: 7,
  size_kib: 12_800,
  written_at: daysFromNow(-2),
  ...changes,
});

/** What the page says of the index: each thing that is said, with what is said of it. */
async function facts() {
  const list = await screen.findByRole("list", { name: "The search index" });
  return within(list)
    .getAllByRole("listitem")
    .map((item) => item.textContent);
}

afterEach(() => {
  vi.useRealTimers();
});

describe("the page about the search index", () => {
  it("says what state it is in, when it was last written and how large it is", async () => {
    mockApi({ "GET /api/session": () => anaAs("admin"), [STATE]: () => info() });
    renderApp(path);
    expect(await screen.findByRole("heading", { level: 1, name: "Search index" })).toBeVisible();
    expect(await facts()).toEqual(["StateReady", "Last written2 days ago", "Size12.5 MB"]);
  });

  it("says nothing of how many pages there are: some of them the admin cannot open", async () => {
    mockApi({ "GET /api/session": () => anaAs("owner"), [STATE]: () => info() });
    renderApp(path);
    await facts();
    expect(document.body).not.toHaveTextContent(/4[,.]?321/);
    expect(document.body).not.toHaveTextContent(/\b7 pages/);
  });

  it("says how far it is while it is being built, and asks until it is ready", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    let state: SearchIndexInfo["state"] = { index: "building", percent: 40 };
    const api = mockApi({
      "GET /api/session": () => anaAs("admin"),
      [STATE]: () => info({ state }),
    });
    renderApp(path);
    expect((await facts())[0]).toBe(
      "StateBeing built: 40% read. Until it is ready, a search may miss pages.",
    );
    const asked = api.calls(STATE).length;
    state = { index: "ready" };
    await act(() => vi.advanceTimersByTimeAsync(2100));
    await waitFor(async () => expect((await facts())[0]).toBe("StateReady"));
    expect(api.calls(STATE).length).toBeGreaterThan(asked);
    // What is ready does not change by itself: nothing more is asked.
    const then = api.calls(STATE).length;
    await act(() => vi.advanceTimersByTimeAsync(10_000));
    expect(api.calls(STATE)).toHaveLength(then);
  });

  it("says so when nothing was written to it since the server started", async () => {
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [STATE]: () => info({ written_at: null }),
    });
    renderApp(path);
    expect((await facts())[1]).toBe("Last writtenNot since the server was started");
  });

  it("says that it could not be loaded, and asks again on request", async () => {
    const user = userEvent.setup();
    let down = true;
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [STATE]: () => (down ? apiFailure("unavailable") : info()),
    });
    renderApp(path);
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load the search index.");
    down = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect((await facts())[0]).toBe("StateReady");
  });

  it("is in the navigation for admins, and not for members, who are told who may open it", async () => {
    mockApi({ "GET /api/session": () => anaAs("member") });
    renderApp(path);
    expect(await screen.findByRole("note")).toHaveTextContent(
      "Only admins and owners of Family can see its search index.",
    );
    const nav = screen.getByRole("navigation", { name: "Family settings" });
    expect(within(nav).queryByRole("link", { name: "Search index" })).not.toBeInTheDocument();
  });
});

describe("the size of an index, in words", () => {
  it.each([
    [0, "Empty"],
    [300, "300 kB"],
    [1024, "1 MB"],
    [12_800, "12.5 MB"],
    [204_800, "200 MB"],
    [1_572_864, "1.5 GB"],
  ])("%d KiB is %s", (kib, words) => {
    expect(sizeWords(kib)).toBe(words);
  });
});

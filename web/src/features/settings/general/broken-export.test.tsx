import { act, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { LastExport } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testTime } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { anaAs } from "../test-data";

const LAST = "GET /api/workspaces/{workspace_id}/export/state";
const began_at = testTime("2026-12-31T10:00:00Z");

/** The browser would go to the address and save what comes. */
const stay = (event: Event) => event.preventDefault();

describe("a download that breaks off", () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    window.addEventListener("click", stay);
  });
  afterEach(() => {
    window.removeEventListener("click", stay);
    vi.useRealTimers();
  });

  const later = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

  it("says why, and nobody asks any more once nothing runs", async () => {
    let last: LastExport = { state: "never" };
    const api = mockApi({ "GET /api/session": () => anaAs("member"), [LAST]: () => last });
    renderApp("/w/family/settings/general");
    const link = await screen.findByRole("link", { name: "As Markdown" });
    act(() => link.click());
    await vi.waitFor(() => expect(api.calls(LAST)).toHaveLength(1));
    last = { state: "running", began_at };
    await later(5_000);
    last = { state: "broke_off", began_at, ended_at: began_at, why: "took_too_long" };
    await later(5_000);
    expect(await screen.findAllByText(/An export may take twelve hours/)).not.toHaveLength(0);

    await later(130_000);
    const asked = api.calls(LAST).length;
    await later(60_000);
    expect(api.calls(LAST)).toHaveLength(asked);
  });

  it("says nothing of one from before, also if the first look fails", async () => {
    let last: LastExport | null = null;
    const api = mockApi({
      "GET /api/session": () => anaAs("member"),
      [LAST]: () => last ?? apiFailure("unavailable"),
    });
    renderApp("/w/family/settings/general");
    const link = await screen.findByRole("link", { name: "As Markdown" });
    act(() => link.click());
    await vi.waitFor(() => expect(api.calls(LAST).length).toBeGreaterThan(0));
    last = { state: "broke_off", began_at, ended_at: began_at, why: "took_too_long" };
    await later(20_000);
    expect(screen.queryAllByText(/An export may take twelve hours/)).toHaveLength(0);
    // The one that was asked for begins at last, and breaks off as well.
    const now = testTime("2026-12-31T11:00:00Z");
    last = { state: "broke_off", began_at: now, ended_at: now, why: "not_enough_memory" };
    await later(10_000);
    expect(await screen.findAllByText(/had not enough memory/)).not.toHaveLength(0);
  });
});

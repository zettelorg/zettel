import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { SearchResponse } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aNode } from "@/test/pages";
import { aHit, found } from "@/test/search";
import { addressOf, W } from "@/test/workspace";

import { GUESS_AFTER_MS } from "./guesses";
import { openTitles } from "./open-titles";
import { highlighted, openSwitcher, options, packing } from "./screen-testing";
import { fakeTitleIndex } from "./testing";

/**
 * The switcher's clock, turned by the test: the moment after which guesses are shown passes when
 * a test says so, however slow the machine is.
 */
const clock = vi.hoisted(() => {
  let now = 0;
  const timers = new Set<{ at: number; run: () => void }>();
  return {
    now: () => now,
    after: (ms: number, run: () => void) => {
      const timer = { at: now + ms, run };
      timers.add(timer);
      return () => {
        timers.delete(timer);
      };
    },
    pass: (ms: number) => {
      now += ms;
      for (const timer of [...timers]) {
        if (timer.at > now) continue;
        timers.delete(timer);
        timer.run();
      }
    },
    forget: () => {
      timers.clear();
    },
  };
});

vi.mock(import("./open-titles"));
vi.mock(import("./view"), async (original) => ({
  ...(await original()),
  wallClock: { now: clock.now, after: clock.after },
}));

beforeEach(() => {
  vi.mocked(openTitles).mockImplementation(fakeTitleIndex);
});

afterEach(() => {
  clock.forget();
});

const SEARCH = `POST ${W}/search`;
const minutes = aNode(22, { title: "Minutes of May" });
const similar = () => screen.queryByRole("group", { name: "Similar titles" });
const inText = () => screen.findByRole("group", { name: "Pages" });
/** What somebody types who misspells the second word of "Packing list". */
const MISSPELT = "packing lizt";

/** The switcher on a server whose answer the test holds back until it lets it go. */
async function held(answer: () => SearchResponse | ReturnType<typeof apiFailure>) {
  const gate = deferred();
  const app = await openSwitcher({
    more: {
      [SEARCH]: async () => {
        await gate.promise;
        return answer();
      },
    },
  });
  const asked = () => waitFor(() => expect(app.api.calls(SEARCH)).not.toHaveLength(0));
  return { ...app, answer: gate.resolve, asked };
}

describe("a title that only resembles what was typed", () => {
  it("waits for the server, and is listed as a similar title when the server has nothing", async () => {
    const { user, answer, asked, router } = await held(() => found([]));
    // All of it at once, so that no row of a shorter text is left on screen.
    await user.paste(MISSPELT);
    await asked();
    // The server is still looking: no guess, and no word about nothing being found.
    expect(options()).toEqual([]);
    expect(screen.queryByText(/Nothing found/)).not.toBeInTheDocument();
    answer();
    const group = await screen.findByRole("group", { name: "Similar titles" });
    expect(within(group).getByRole("option")).toHaveTextContent("Packing list");
    expect(highlighted()).toContain("Packing list");
    expect(screen.queryByText(/Nothing found/)).not.toBeInTheDocument();
    // The offer of a new page came with it, below: nothing moves for either.
    const listed = screen.getAllByRole("option").map((option) => option.textContent);
    expect(listed.map((text) => text.slice(0, 8))).toEqual(["Packing ", "New page"]);
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
  });

  it("is not listed at all when the server has a page with all that was typed", async () => {
    const { user, answer, asked } = await held(() => found([aHit(minutes)]));
    await user.paste(MISSPELT);
    await asked();
    answer();
    expect(within(await inText()).getByRole("option")).toHaveTextContent("Minutes of May");
    expect(similar()).not.toBeInTheDocument();
    expect(options()).toHaveLength(1);
    expect(highlighted()).toContain("Minutes of May");
  });

  it.each([
    ["has too much to do", "rate_limited", "The server cannot search right now."],
    [
      "finds too much to look through",
      "search_too_broad",
      "This search matches too much to look through. Add a word or a filter.",
    ],
  ] as const)(
    "is listed when the server %s, with a line that says so",
    async (_why, code, line) => {
      const { user, answer, asked } = await held(() => apiFailure(code));
      await user.paste(MISSPELT);
      await asked();
      expect(options()).toEqual([]);
      answer();
      expect(await screen.findByText(line)).toBeVisible();
      const group = await screen.findByRole("group", { name: "Similar titles" });
      expect(within(group).getByRole("option")).toHaveTextContent("Packing list");
      expect(screen.queryByText(/Nothing found/)).not.toBeInTheDocument();
    },
  );

  it("opens with an Enter that was pressed before the server had answered", async () => {
    const { user, answer, asked, router } = await held(() => found([]));
    await user.paste(MISSPELT);
    await user.keyboard("{Enter}");
    await asked();
    expect(router.state.location.pathname).not.toBe(addressOf(packing));
    answer();
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
  });
});

describe("a server that takes long", () => {
  it("has the similar titles shown after a moment, where they stay when it answers", async () => {
    const { user, answer, asked } = await held(() => found([aHit(minutes)]));
    await user.paste(MISSPELT);
    await asked();
    expect(similar()).not.toBeInTheDocument();
    // The clock is turned: nothing here waits for it.
    act(() => clock.pass(GUESS_AFTER_MS));
    const group = await screen.findByRole("group", { name: "Similar titles" });
    const guess = within(group).getByRole("option");
    expect(guess).toHaveTextContent("Packing list");
    // It may not be what was meant: Enter does not open it until the server has had its say.
    expect(highlighted()).toBe("");

    answer();
    const late = await screen.findByRole("group", { name: "More pages" });
    expect(within(late).getByRole("option")).toHaveTextContent("Minutes of May");
    // The guess is where it was, and the page with all that was typed is the one Enter opens.
    expect(within(group).getByRole("option")).toBe(guess);
    expect(options().map((text) => text.slice(0, 12))).toEqual(["Packing list", "Minutes of M"]);
    expect(highlighted()).toContain("Minutes of May");
  });
});

describe("what a page that the server found says of itself", () => {
  /** The row once it says so: a title that this browser finds is there before. */
  const row = (says: RegExp) => screen.findByRole("option", { name: says });

  it("that it only resembles what was typed, in few words", async () => {
    const { user } = await openSwitcher({
      more: { [SEARCH]: () => found([aHit(minutes, { certainty: "guessed" })]) },
    });
    await user.keyboard("minuets");
    expect(await row(/Similar to what you typed/)).toHaveTextContent("Minutes of May");
  });

  it("how it was found instead, where the server knows that", async () => {
    const hit = aHit(minutes, { certainty: "guessed", reason: { why: "respelled" } });
    const { user } = await openSwitcher({ more: { [SEARCH]: () => found([hit]) } });
    await user.keyboard("minuets");
    const listed = await row(/Found with another spelling/);
    expect(listed).not.toHaveTextContent("Similar to what you typed");
  });

  it("that only its first part can be searched, beside why it is listed", async () => {
    const hit = aHit(minutes, { coverage: "in_part", reason: { why: "respelled" } });
    const { user } = await openSwitcher({ more: { [SEARCH]: () => found([hit]) } });
    await user.keyboard("minuets");
    expect(await row(/Found with another spelling/)).toHaveTextContent(
      "Found with another spelling · Only the first part of this long page is searched",
    );
  });

  it("nothing more than its title when it has all that was typed and is searched whole", async () => {
    const { user } = await openSwitcher({ more: { [SEARCH]: () => found([aHit(minutes)]) } });
    await user.keyboard("minutes");
    const text = (await row(/^Minutes of May/)).textContent;
    expect(text).not.toContain("Similar");
    expect(text).not.toContain("first part");
  });
});

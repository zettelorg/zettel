import { act, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";

import type { SearchRequest } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { aNode } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";
import { aHit, found, parts } from "@/test/search";
import { addressOf, W } from "@/test/workspace";

import { openTitles } from "./open-titles";
import { openSwitcher, options } from "./screen-testing";
import { fakeTitleIndex } from "./testing";

vi.mock(import("./open-titles"));

beforeEach(() => {
  vi.mocked(openTitles).mockImplementation(fakeTitleIndex);
});

const leave = aNode(21, { title: "Annual leave" });
const minutes = aNode(22, { title: "Minutes of May" });
const like = aHit(leave, {
  reason: { why: "by_meaning" },
  certainty: "guessed",
  found_in: ["text"],
  snippet: { parts: parts("Whoever is ill calls"), start: "whole", end: "cut", heading: null },
});

async function searching(answer: (asked: SearchRequest) => ReturnType<typeof found>) {
  const asked: SearchRequest[] = [];
  const app = await openSwitcher({
    more: {
      [`POST ${W}/search`]: ({ body }) => {
        asked.push(body);
        return answer(body);
      },
    },
  });
  return { ...app, asked };
}

it("lists similar pages below what the words have found, and opens one", async () => {
  const { user, router, asked } = await searching(({ typing }) =>
    typing === "complete"
      ? found([aHit(minutes)], { meaning: "ready", similar: [like] })
      : found([aHit(minutes)], { meaning: "not_asked" }),
  );
  await user.paste("sick calls");
  const similar = within(await screen.findByRole("group", { name: "Similar pages" }));
  const row = similar.getByRole("option");
  expect(row).toHaveTextContent("Annual leave");
  expect(row).toHaveTextContent("Whoever is ill calls …");
  // The heading says why it is there.
  expect(row).not.toHaveTextContent("Similar to what you typed");
  expect(options()).toHaveLength(2);
  const [first, second] = asked.slice(-2);
  expect(second).toEqual({ ...first, typing: "complete" });
  await user.click(row);
  await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(leave)));
});

it("says nothing when the server cannot tell", async () => {
  let refused = 0;
  const app = await openSwitcher({
    more: {
      [`POST ${W}/search`]: ({ body }) => {
        if (body.typing !== "complete") return found([aHit(minutes)], { meaning: "not_asked" });
        refused += 1;
        return apiFailure("unavailable");
      },
    },
  });
  await app.user.paste("sick calls");
  await waitFor(() => expect(refused).toBe(1));
  await waitFor(() => expect(app.queryClient.isFetching()).toBe(0));
  expect(options()).toHaveLength(1);
  expect(screen.queryByRole("group", { name: "Similar pages" })).toBeNull();
});

it("takes a page off the screen that its reader may not open any more, also one that no tree has", async () => {
  let isTaken = false;
  const { user, say, asked } = await searching(({ typing }) =>
    typing === "complete"
      ? found([], { meaning: "ready", similar: isTaken ? [] : [like] })
      : found([], { meaning: "not_asked" }),
  );
  await user.paste("sick calls");
  await screen.findByRole("group", { name: "Similar pages" });
  const before = asked.length;
  isTaken = true;
  act(() => say({ type: "access_changed" }));
  // At once, and not when the next answer comes.
  expect(screen.queryByRole("group", { name: "Similar pages" })).toBeNull();
  await waitFor(() => expect(asked.length).toBeGreaterThan(before));
  await waitFor(() => expect(screen.getAllByText(/^Nothing found for/)).not.toHaveLength(0));
});

it("says nothing when the server cannot tell the second time", async () => {
  let complete = 0;
  const app = await openSwitcher({
    more: {
      [`POST ${W}/search`]: ({ body }) => {
        if (body.typing !== "complete") return found([aHit(minutes)], { meaning: "not_asked" });
        if (body.text === "sick calls") complete += 1;
        return complete === 2
          ? apiFailure("unavailable")
          : found([aHit(minutes)], { meaning: "ready", similar: [like] });
      },
    },
  });
  await app.user.paste("sick calls");
  await screen.findByRole("group", { name: "Similar pages" });
  await app.user.keyboard("s{Backspace}");
  await waitFor(() => expect(complete).toBe(2));
  await waitFor(() => expect(app.queryClient.isFetching()).toBe(0));
  expect(screen.queryByRole("group", { name: "Similar pages" })).toBeNull();
  expect(screen.queryAllByText("Something went wrong on the server. Try again.")).toEqual([]);
});

it("takes a row of a database that was found by its words off the screen, which no tree has", async () => {
  let isTaken = false;
  const row = aNode(23, { title: "Salaries" });
  const { user, say } = await searching(() =>
    found(isTaken ? [aHit(minutes)] : [aHit(row), aHit(minutes)], { meaning: "off" }),
  );
  await user.paste("sick calls");
  await screen.findByRole("option", { name: /^Salaries/ });
  isTaken = true;
  act(() => say({ type: "access_changed" }));
  await waitFor(() => expect(screen.queryByRole("option", { name: /^Salaries/ })).toBeNull());
  expect(screen.getByRole("option", { name: /^Minutes of May/ })).toBeVisible();
});

it("has a model on another computer loaded when it opens, and asks nothing without one", async () => {
  for (const searched_elsewhere of [false, true]) {
    const app = await openSwitcher({
      more: {
        "GET /api/session": () =>
          signedIn({ searched_elsewhere, workspaces: [aWorkspace({ role: "owner" })] }),
      },
    });
    await waitFor(() => expect(app.queryClient.isFetching()).toBe(0));
    const asked = app.api.calls("GET /api/workspaces/{workspace_id}/search/meaning");
    expect(asked).toHaveLength(searched_elsewhere ? 1 : 0);
    app.unmount();
  }
});

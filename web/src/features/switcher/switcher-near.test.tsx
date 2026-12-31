import { screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";

import type { SearchRequest } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { aNode } from "@/test/pages";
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

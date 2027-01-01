import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { listOf } from "@/test/lists";
import { addressOf, openApp, W } from "@/test/workspace";
import { settle } from "@/test/rest";

import {
  chipNames,
  home,
  ideas,
  openPlan,
  plan,
  slowHands,
  tagField,
  tagServer,
  work,
} from "./testing";

const P = `${W}/pages/{page_id}`;
const field = tagField;
const chips = chipNames;

describe("tags that could not be loaded", () => {
  it("are not taken for no tags: one quiet line says so, and nothing can be added to them", async () => {
    const server = tagServer([home, ideas, work], [work, home, ideas]);
    let down = true;
    const { api, user } = await openApp({
      pages: [plan],
      at: addressOf(plan),
      more: {
        ...server.handlers,
        [`GET ${P}/tags`]: () => (down ? apiFailure("unavailable") : listOf([home, ideas, work])),
      },
    });
    const line = await screen.findByText(/The tags of this page could not be loaded\./);
    expect(line.tagName).toBe("P");
    expect(screen.queryByRole("combobox", { name: "Add a tag" })).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    down = false;
    await user.click(within(line).getByRole("button", { name: "Try again" }));
    const tags = await screen.findByRole("region", { name: "Tags" });
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Ideas", "Work"]));
    expect(await field()).toBeInTheDocument();
    expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(0);
  });
});

describe("changes to the tags of a page that are on their way", () => {
  it("are sent one after another when tags are added, in the order they were typed", async () => {
    const server = tagServer();
    const first = deferred();
    const { user, api } = await openPlan(server, {
      more: {
        [`PUT ${P}/tags/{tag_id}`]: async ({ path }) => {
          if (path.tag_id === ideas.id) await first.promise;
          server.tag({ ...home, id: path.tag_id });
          return { id: path.page_id, tags: [] };
        },
      },
    });
    await user.click(await field());
    await user.keyboard("idea{Enter}hom{Enter}");
    await waitFor(() => expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(1));
    await settle();
    // The second waits for the answer to the first.
    expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(1);
    first.resolve();
    await waitFor(() => expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(2));
    expect(api.calls(`PUT ${P}/tags/{tag_id}`).map(({ path }) => path)).toMatchObject([
      { tag_id: ideas.id },
      { tag_id: home.id },
    ]);
  });

  it("hold the tab until the server has a tag that was added, or has said no to it", async () => {
    const isHeld = () => {
      const leaving = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(leaving);
      return leaving.defaultPrevented;
    };
    const server = tagServer();
    const answers = [deferred(), deferred()];
    const all = [...answers];
    const { user } = await openPlan(server, {
      more: {
        [`PUT ${P}/tags/{tag_id}`]: async ({ path }) => {
          const turn = answers.shift();
          await turn?.promise;
          if (answers.length === 0) return apiFailure("forbidden", { message: "no" });
          server.tag({ ...home, id: path.tag_id });
          return { id: path.page_id, tags: [] };
        },
      },
    });
    expect(isHeld()).toBe(false);
    await user.click(await field());
    await user.keyboard("idea{Enter}hom{Enter}");
    await waitFor(() => expect(isHeld()).toBe(true));
    all[0]?.resolve();
    await waitFor(() => expect(answers).toHaveLength(0));
    await settle();
    expect(isHeld()).toBe(true);
    all[1]?.resolve();
    await waitFor(() => expect(isHeld()).toBe(false));
  });

  it("are sent one after another when tags are taken off", async () => {
    const server = tagServer([home, ideas, work], [work, home, ideas]);
    const first = deferred();
    const { tags, user, api } = await openPlan(server, {
      more: {
        [`DELETE ${P}/tags/{tag_id}`]: async ({ path }) => {
          if (path.tag_id === ideas.id) await first.promise;
          return { id: path.page_id, tags: [] };
        },
      },
    });
    const pause = slowHands();
    await waitFor(() => expect(chips(tags)).toHaveLength(3));
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Ideas" }));
    pause();
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Work" }));
    await waitFor(() => expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(1));
    await settle();
    expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(1);
    first.resolve();
    await waitFor(() => expect(api.calls(`DELETE ${P}/tags/{tag_id}`)).toHaveLength(2));
  });

  it("do not have the server asked for the tags until the last of them is answered", async () => {
    const server = tagServer();
    const [first, second] = [deferred(), deferred()];
    const { user, api } = await openPlan(server, {
      more: {
        [`PUT ${P}/tags/{tag_id}`]: async ({ path }) => {
          await (path.tag_id === home.id ? second : first).promise;
          server.tag({ ...home, id: path.tag_id });
          return { id: path.page_id, tags: [] };
        },
      },
    });
    await user.click(await field());
    const asked = () => api.calls(`GET ${P}/tags`).length + api.calls(`GET ${W}/tags`).length;
    await waitFor(() => expect(api.calls(`GET ${W}/tags`)).not.toHaveLength(0));
    await user.keyboard("idea{Enter}hom{Enter}");
    const before = asked();
    // The first is answered and the second is on its way: what the server says now is older
    // than the second, and would take it off the screen.
    first.resolve();
    await waitFor(() => expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(2));
    await settle();
    expect(asked()).toBe(before);
    second.resolve();
    await waitFor(() => expect(asked()).toBeGreaterThan(before));
  });

  it("stay on screen when the page's tags were not known yet, until the server has said all of them", async () => {
    const server = tagServer([home, ideas, work], [work]);
    const known = deferred();
    const { tags, user, api } = await openPlan(server, {
      more: {
        [`GET ${P}/tags`]: async () => {
          await known.promise;
          return listOf([home, work]);
        },
      },
    });
    await user.click(await field());
    await user.keyboard("hom{Enter}");
    await waitFor(() => expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(1));
    // One tag is not all of them: the answer about the rest is waited for, and the new one stays.
    await settle();
    expect(chips(tags)).toEqual(["Home"]);
    known.resolve();
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
  });

  it("are not undone on screen by an answer that was asked for before them", async () => {
    const server = tagServer();
    const [stale, first, second] = [deferred(), deferred(), deferred()];
    let next: "now" | "late" = "now";
    const { tags, user, api, say } = await openPlan(server, {
      more: {
        [`GET ${W}/pages`]: () => listOf([plan]),
        [`GET ${P}/tags`]: async () => {
          if (next === "now") return listOf([]);
          // Asked for before the tags were added, and answered after: it has none of them.
          next = "now";
          await stale.promise;
          return listOf([]);
        },
        [`PUT ${P}/tags/{tag_id}`]: async ({ path }) => {
          await (path.tag_id === home.id ? second : first).promise;
          return { id: path.page_id, tags: [] };
        },
      },
    });
    await user.click(await field());
    const before = api.calls(`GET ${P}/tags`).length;
    next = "late";
    say({ type: "pages_changed", page_ids: [plan.id] });
    await waitFor(() => expect(api.calls(`GET ${P}/tags`)).toHaveLength(before + 1));
    await user.keyboard("idea{Enter}hom{Enter}");
    // The first is confirmed, the second is on its way, and then the old answer arrives.
    first.resolve();
    await waitFor(() => expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(2));
    stale.resolve();
    await settle();
    expect(chips(tags)).toEqual(["Ideas", "Home"]);
    second.resolve();
  });
});

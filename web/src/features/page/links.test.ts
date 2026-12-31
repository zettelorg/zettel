import { QueryClient } from "@tanstack/react-query";
import { waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import { keys } from "@/api/keys";
import type { LinkPreview, LinkPreviewList, LinkPreviewState } from "@/api/types";
import type { AskedOfServer, Followed } from "@/editor";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";

import { linkSource } from "./links";

const workspace = testId("WorkspaceId", 1);
const page = testId("PageId", 2);
const PREVIEWS = "/api/workspaces/{workspace_id}/pages/{page_id}/link-previews";
const TRIP = "https://example.org/trip";
const OTHER = "https://example.org/other";

const FOUND = {
  title: "A trip to the coast",
  description: "Three days by the sea, and what to bring.",
  host: "www.example.org",
  picture: null,
  fetched_at: testTime("2026-03-01T10:00:00Z"),
};

const preview = (href: string, state: LinkPreviewState): LinkPreview => ({
  id: testId("LinkPreviewId", 1),
  href,
  state,
  shown: state === "ready" ? FOUND : null,
});

const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
const stops: (() => void)[] = [];

afterEach(() => {
  for (const stop of stops.splice(0)) stop();
  client.clear();
});

/** Follows a value as a block does, until the test ends. */
function follow<Value>(followed: Followed<Value>): Followed<Value> {
  stops.push(followed.subscribe(() => undefined));
  return followed;
}

const linksOf = (asked: AskedOfServer<ReadonlyMap<string, LinkPreview>>): string[] =>
  asked.is === "here" ? [...asked.value.keys()] : [asked.is];

const INFO = {
  name: "Zettel",
  version: "1.0.0",
  ui: null,
  link_previews: "on",
  embeds: "off",
} as const;

describe("what the server knows of the links of a page", () => {
  it("is asked for when a block follows it and not before, and then in every part", async () => {
    const second = { ...preview(OTHER, "waiting"), id: testId("LinkPreviewId", 2) };
    const parts: Record<string, LinkPreviewList> = {
      first: { items: [preview(TRIP, "ready")], next: second.id },
      [second.id]: { items: [second], next: null },
    };
    const api = mockApi({
      "GET /api/info": () => INFO,
      [`GET ${PREVIEWS}`]: ({ query }) =>
        parts[query["after"] ?? "first"] ?? apiFailure("not_found"),
    });
    const links = linkSource(client, workspace, page);
    expect(linksOf(links.previews.get())).toEqual(["loading"]);
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(0);
    expect(api.calls("GET /api/info")).toHaveLength(0);

    const previews = follow(links.previews);
    await waitFor(() => expect(linksOf(previews.get())).toEqual([TRIP, OTHER]));
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(2);
    // The same answer is the same object, so that nothing is drawn again for it.
    expect(previews.get()).toBe(previews.get());

    // What the server offers is asked once, for all pages that are opened here.
    const offers = follow(links.offers);
    await waitFor(() =>
      expect(offers.get()).toEqual({ is: "here", value: { link_previews: "on", embeds: "off" } }),
    );
    follow(linkSource(client, workspace, testId("PageId", 3)).offers);
    expect(api.calls("GET /api/info")).toHaveLength(1);
  });

  it("is read again when the server says that the page has changed", async () => {
    let known = [preview(TRIP, "waiting")];
    const api = mockApi({ [`GET ${PREVIEWS}`]: () => ({ items: known, next: null }) });
    const previews = follow(linkSource(client, workspace, page).previews);
    await waitFor(() => expect(linksOf(previews.get())).toEqual([TRIP]));
    known = [preview(TRIP, "ready")];
    // What the announcement of a changed page does, in `features/tree/events.ts`.
    await client.invalidateQueries({ queryKey: keys.page(workspace, page) });
    await waitFor(() => {
      const now = previews.get();
      expect(now.is === "here" && now.value.get(TRIP)?.state).toBe("ready");
    });
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(2);
  });

  it("has the link that the server took on at once, without the list being read again", async () => {
    const api = mockApi({
      [`GET ${PREVIEWS}`]: () => ({ items: [], next: null }),
      [`POST ${PREVIEWS}`]: () => preview(TRIP, "waiting"),
    });
    const links = linkSource(client, workspace, page);
    const previews = follow(links.previews);
    await waitFor(() => expect(linksOf(previews.get())).toEqual([]));
    await links.find(TRIP);
    expect(api.calls(`POST ${PREVIEWS}`)[0]?.body).toEqual({ href: TRIP });
    expect(linksOf(previews.get())).toEqual([TRIP]);
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(1);
  });

  it("reads the whole list when the server took a link on and the list had never come", async () => {
    let isDown = true;
    const all = [
      preview(OTHER, "ready"),
      { ...preview(TRIP, "waiting"), id: testId("LinkPreviewId", 2) },
    ];
    const api = mockApi({
      [`GET ${PREVIEWS}`]: () => (isDown ? apiFailure("internal") : { items: all, next: null }),
      [`POST ${PREVIEWS}`]: () => preview(TRIP, "waiting"),
    });
    const links = linkSource(client, workspace, page);
    const previews = follow(links.previews);
    await waitFor(() => expect(linksOf(previews.get())).toEqual(["failed"]));
    isDown = false;
    await links.find(TRIP);
    // One link is not the list: the other one is still known to the server.
    await waitFor(() => expect(linksOf(previews.get())).toEqual([OTHER, TRIP]));
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(2);
  });

  it("fails with what the server said when it does not take a link on", async () => {
    const words = "Too many previews were asked for. Try again in a minute.";
    mockApi({ [`POST ${PREVIEWS}`]: () => apiFailure("rate_limited", { message: words }) });
    const error: unknown = await linkSource(client, workspace, page)
      .find(TRIP)
      .catch((refusal: unknown) => refusal);
    expect(error instanceof ApiError && error.body?.message).toBe(words);
  });

  it("says when the server did not answer, and asks again only for that", async () => {
    let isDown = true;
    const api = mockApi({
      "GET /api/info": () => INFO,
      [`GET ${PREVIEWS}`]: () => (isDown ? apiFailure("internal") : { items: [], next: null }),
    });
    const links = linkSource(client, workspace, page);
    const [previews, offers] = [follow(links.previews), follow(links.offers)];
    await waitFor(() => expect(linksOf(previews.get())).toEqual(["failed"]));
    await waitFor(() => expect(offers.get().is).toBe("here"));
    isDown = false;
    links.again();
    await waitFor(() => expect(linksOf(previews.get())).toEqual([]));
    expect(api.calls("GET /api/info")).toHaveLength(1);
  });

  it("has the picture of a preview from this server, as a file of the page", () => {
    const file = testId("FileId", 7);
    expect(linkSource(client, workspace, page).picture(file)).toBe(
      `/api/workspaces/${workspace}/pages/${page}/files/${file}?disposition=inline`,
    );
  });
});

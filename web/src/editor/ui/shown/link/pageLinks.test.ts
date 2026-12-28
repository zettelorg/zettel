import { QueryClient } from "@tanstack/react-query";
import { waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { LinkPreview, LinkPreviewList } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";

import type { Asked, Followed } from "./links";
import { pageLinks } from "./pageLinks";
import { FOUND, preview, TRIP } from "./testing";

const workspace = testId("WorkspaceId", 1);
const page = testId("PageId", 2);
const PREVIEWS = "/api/workspaces/{workspace_id}/pages/{page_id}/link-previews";
const OTHER = "https://example.org/other";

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

const linksOf = (asked: Asked<ReadonlyMap<string, LinkPreview>>): string[] =>
  asked.is === "here" ? [...asked.value.keys()] : [asked.is];

const INFO = { name: "Zettel", version: "1.0.0", link_previews: "on", embeds: "off" } as const;

describe("what a page knows of its links", () => {
  it("asks the server for nothing until a block follows it, and then for every part", async () => {
    const second = { ...preview(OTHER, "waiting", null), id: testId("LinkPreviewId", 2) };
    const parts: Record<string, LinkPreviewList> = {
      first: { previews: [preview(TRIP, "ready", FOUND)], next: second.id },
      [second.id]: { previews: [second], next: null },
    };
    const api = mockApi({
      "GET /api/info": () => INFO,
      [`GET ${PREVIEWS}`]: ({ query }) =>
        parts[query["after"] ?? "first"] ?? apiFailure("not_found"),
    });
    const links = pageLinks(client, workspace, page);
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
    follow(pageLinks(client, workspace, testId("PageId", 3)).offers);
    expect(api.calls("GET /api/info")).toHaveLength(1);
  });

  it("reads them again when the server says that the page has changed", async () => {
    let known = [preview(TRIP, "waiting", null)];
    const api = mockApi({ [`GET ${PREVIEWS}`]: () => ({ previews: known, next: null }) });
    const previews = follow(pageLinks(client, workspace, page).previews);
    await waitFor(() => expect(linksOf(previews.get())).toEqual([TRIP]));
    known = [preview(TRIP, "ready", FOUND)];
    // What the announcement of a changed page does, in `features/tree/events.ts`.
    await client.invalidateQueries({ queryKey: keys.page(workspace, page) });
    await waitFor(() => {
      const now = previews.get();
      expect(now.is === "here" && now.value.get(TRIP)?.state).toBe("ready");
    });
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(2);
  });

  it("has the server fetch once for a press, and shows what came of it", async () => {
    let answer: (preview: LinkPreview) => void = () => undefined;
    const api = mockApi({
      [`GET ${PREVIEWS}`]: () => ({ previews: [], next: null }),
      [`POST ${PREVIEWS}`]: () => new Promise<LinkPreview>((resolve) => (answer = resolve)),
    });
    const links = pageLinks(client, workspace, page);
    const previews = follow(links.previews);
    await waitFor(() => expect(linksOf(previews.get())).toEqual([]));
    links.ask(TRIP);
    links.ask(TRIP);
    expect(links.tries.get().get(TRIP)).toEqual({ is: "asking" });
    await waitFor(() => expect(api.calls(`POST ${PREVIEWS}`)).toHaveLength(1));
    expect(api.calls(`POST ${PREVIEWS}`)[0]?.body).toEqual({ href: TRIP });
    answer(preview(TRIP, "waiting", null));
    await waitFor(() => expect(linksOf(previews.get())).toEqual([TRIP]));
    expect(links.tries.get().size).toBe(0);
    // Without the server having been asked for the list once more.
    expect(api.calls(`GET ${PREVIEWS}`)).toHaveLength(1);
  });

  it("says in the server's words why it did not fetch, and can be asked again", async () => {
    const words = "Too many previews were asked for. Try again in a minute.";
    const api = mockApi({
      [`POST ${PREVIEWS}`]: () => apiFailure("rate_limited", { message: words }),
    });
    const links = pageLinks(client, workspace, page);
    links.ask(TRIP);
    await waitFor(() => expect(links.tries.get().get(TRIP)).toEqual({ is: "refused", words }));
    links.ask(TRIP);
    await waitFor(() => expect(api.calls(`POST ${PREVIEWS}`)).toHaveLength(2));
  });

  it("says when the server did not answer, and asks again only for that", async () => {
    let isDown = true;
    const api = mockApi({
      "GET /api/info": () => INFO,
      [`GET ${PREVIEWS}`]: () => (isDown ? apiFailure("internal") : { previews: [], next: null }),
    });
    const links = pageLinks(client, workspace, page);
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
    expect(pageLinks(client, workspace, page).picture(file)).toBe(
      `/api/workspaces/${workspace}/pages/${page}/files/${file}?disposition=inline`,
    );
  });
});

import { describe, expect, it, vi } from "vitest";

import { ServerPath, TO_PAGE } from "../shared/bridge.ts";

import { ServerAddress } from "./server.ts";
import { goAnew, goWithin, type Page } from "./within.ts";

const ORIGIN = "https://notes.example.org";

function server(): ServerAddress {
  const read = ServerAddress.remembered(ORIGIN);
  if (read === null) throw new Error("no address");
  return read;
}

function path(raw: string): ServerPath {
  const read = ServerPath.read(raw, ORIGIN);
  if (read === null) throw new Error(`${raw} is no path`);
  return read;
}

/** A page as the browser tells of it, and what was sent to its script. */
function pageAt(url: string, more: Partial<Pick<Page, "origin" | "parent">> = {}) {
  const send = vi.fn<Page["send"]>();
  const origin = URL.canParse(url) ? new URL(url).origin : "null";
  const page: Page = { url, origin, parent: null, send, ...more };
  return { page, send };
}

describe("sending the page of a server on to another of its pages", () => {
  it("asks the server's own page to go there itself, by a path", () => {
    const { page, send } = pageAt(`${ORIGIN}/w/family`);
    goWithin(page, server(), path("/w/family/p/1?x=1#top"));
    expect(send.mock.calls).toEqual([[TO_PAGE.go, "/w/family/p/1?x=1#top"]]);
  });

  it("asks nothing of a page that is there already", () => {
    const { page, send } = pageAt(`${ORIGIN}/w/family`);
    goWithin(page, server(), path("/w/family"));
    expect(send).not.toHaveBeenCalled();
  });

  it("loads a page once more that is there already, after a sign-in", () => {
    const { page, send } = pageAt(`${ORIGIN}/w/family`);
    goAnew(page, server(), path("/w/family"));
    expect(send.mock.calls).toEqual([[TO_PAGE.go, "/w/family"]]);
  });

  it.each([
    [
      "a page of another place, where the window is for a sign-in",
      pageAt("https://login.example.com/"),
    ],
    ["a page of another server", pageAt("https://other.example.org/w/family")],
    ["the same name over http", pageAt("http://notes.example.org/")],
    [
      "a document that the server keeps in an origin of its own",
      pageAt(`${ORIGIN}/files/1`, { origin: "null" }),
    ],
    ["an empty page", pageAt("about:blank", { origin: ORIGIN })],
    ["a frame", pageAt(`${ORIGIN}/inner`, { parent: pageAt(`${ORIGIN}/`).page })],
  ])("asks nothing of %s", (_what, { page, send }) => {
    goWithin(page, server(), path("/w/family"));
    goAnew(page, server(), path("/w/family"));
    expect(send).not.toHaveBeenCalled();
  });
});

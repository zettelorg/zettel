import type { JSONContent } from "@tiptap/core";

import type { LinkPreview, LinkPreviewContent, LinkPreviewState } from "@/api/types";
import { testId, testTime } from "@/test/ids";

import { storedPage } from "../../../fuzz/seed";
import type { LinkShow } from "../../../schema/kinds";
import { fetched } from "../../lazy";
import { createStore } from "../../store";
import { openStored } from "../../testing";
import { sharedShown } from "../lazy";
import type { Asked, LinkShows, Offers, Try } from "./links";

// As a page has it a moment after it has opened.
await fetched(sharedShown);

export const TRIP = "https://example.org/trip";
export const VIDEO = "https://vimeo.com/76979871";
export const FRAME = "https://player.vimeo.com/video/76979871?dnt=1";

export const here = <Value>(value: Value): Asked<Value> => ({ is: "here", value });

export const FOUND: LinkPreviewContent = {
  title: "A trip to the coast",
  description: "Three days by the sea, and what to bring.",
  host: "www.example.org",
  picture: testId("FileId", 7),
  fetched_at: testTime("2026-03-01T10:00:00Z"),
};

export const preview = (
  href: string,
  state: LinkPreviewState,
  shown: LinkPreviewContent | null,
): LinkPreview => ({ id: testId("LinkPreviewId", 1), href, state, shown });

const byLink = (previews: readonly LinkPreview[]) =>
  here(new Map(previews.map((one) => [one.href, one])));

/** What a page knows of its links, as a test says it, and what was asked of it. */
export function fakeLinks(known: readonly LinkPreview[] = [], shows: Partial<Offers> = {}) {
  const offers = createStore<Asked<Offers>>(here({ link_previews: "on", embeds: "on", ...shows }));
  const previews = createStore(byLink(known));
  const tries = createStore<ReadonlyMap<string, Try>>(new Map());
  const fetched: string[] = [];
  const asked = { fetched, again: 0 };
  const links: LinkShows = {
    offers,
    previews,
    tries,
    again: () => {
      asked.again += 1;
    },
    ask: (href) => {
      fetched.push(href);
    },
    picture: (file) => `/files/${file}`,
  };
  return {
    links,
    offers,
    previews,
    tries,
    asked,
    knows: (now: LinkPreview[]) => previews.set(byLink(now)),
  };
}

export const line = (id: string, text: string): JSONContent => ({
  type: "textBlock",
  attrs: { id },
  content: [{ type: "text", text }],
});

/** A line that is one link, of that kind. */
export const linkLine = (id: string, kind: LinkShow | "paragraph", href: string): JSONContent => ({
  type: "textBlock",
  attrs: { id, kind },
  content: [{ type: "text", text: href, marks: [{ type: "link", attrs: { href } }] }],
});

/** A page with the block between two lines of text, and what it knows of its links. */
export function openLinks(block: JSONContent, links: LinkShows, clientId = 100) {
  const page = storedPage([line("above", "above"), block, line("below", "below")]);
  return openStored(page, { clientId, ui: [{ links }] });
}

/** The element of the block in the middle. */
export const blockOf = ({ editor }: { editor: { view: { dom: HTMLElement } } }): HTMLElement => {
  const block = editor.view.dom.children.item(1);
  if (!(block instanceof HTMLElement)) throw new Error("The page has no such block");
  return block;
};

import { expect, it } from "vitest";

import { pageCases } from "../contract/pages";
import { closeClientsAfterEach, openClient } from "../fuzz/pair";
import { storedPage } from "../fuzz/seed";
import { LINK_SHOWS } from "./kinds";
import { type ShownLink, shownLink } from "./shownLink";

closeClientsAfterEach();

const field = (value: unknown, name: string): unknown =>
  new Map<string, unknown>(Object.entries(value ?? {})).get(name);

const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/**
 * What the server shows of a block, in the editor's words. Such a block has its line, and the first
 * piece of that is under its one link.
 */
function serverShows(block: unknown): ShownLink | null {
  const content = field(block, "content");
  const show = LINK_SHOWS.find((known) => known === field(content, "type"));
  const [first] = list(field(content, "text"));
  const link = list(field(first, "marks")).find((mark) => field(mark, "type") === "link");
  const href = field(link, "href");
  return show !== undefined && typeof href === "string" ? { show, href } : null;
}

/**
 * The server reads these pages from what the editor stores, and its tests hold it to the blocks that
 * are written beside them. So the editor shows a link as something else exactly where the server
 * says that the block is one.
 */
it.each(pageCases)("the editor and the server read the same lines as one link: $name", (page) => {
  const { doc } = openClient(storedPage(page.content)).editor.state;
  const ours = doc.children.map((block) => shownLink(block));
  expect(ours).toEqual(page.blocks.map(serverShows));
});

it("some of those lines are shown as their link, and one of such a kind is not", () => {
  const shown = pageCases.flatMap(({ blocks }) => blocks.map(serverShows));
  expect(shown.filter((link) => link !== null).map(({ show }) => show)).toEqual([...LINK_SHOWS]);
  const kinds = pageCases.flatMap(({ content }) =>
    content.map(({ attrs }) => field(attrs, "kind")),
  );
  expect(kinds.filter((kind) => kind === "link_preview")).toHaveLength(2);
});

it("a line with two links is no link to show, and one link in two pieces is", () => {
  const [trip, other] = ["https://example.org/trip", "https://example.org/other"];
  const piece = (text: string, href: string) => ({
    type: "text",
    text,
    marks: [{ type: "link", attrs: { href } }],
  });
  const line = (id: string, ...content: object[]) => ({
    type: "textBlock",
    attrs: { id, kind: "link_preview" },
    content,
  });
  const page = storedPage([
    line("a", piece("The trip ", trip), piece("there", trip)),
    line("b", piece("The trip ", trip), piece("and another", other)),
    line("c", piece("One", other), { type: "text", text: " " }, piece("two", trip)),
  ]);
  const { doc } = openClient(page).editor.state;
  expect(doc.children.map((block) => shownLink(block))).toEqual([
    { show: "link_preview", href: trip },
    null,
    null,
  ]);
});

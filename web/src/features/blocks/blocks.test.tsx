import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Table2 } from "lucide-react";
import { describe, expect, it } from "vitest";

import type { Block, BlockContent, Inline, Mark, PublicBlock, PublicContent } from "@/api/types";
import { aBlock, words } from "@/test/history";
import { testId } from "@/test/ids";

import { addressOf } from "./address";
import { Blocks } from "./blocks";
import { DRAWN_AT_ONCE } from "./drawn";
import { looksOf } from "./looks";
import { noSources, type BlockSources, type LinkedPage, type ReadBlock } from "./sources";

const of = (content: BlockContent, indent = 0): Block => ({ id: null, indent, content });

const budget = testId("PageId", 11);
const secret = testId("PageId", 12);
const photo = testId("FileId", 1);
const ben = testId("UserId", 2);

/** A reader who may open "Budget", knows Ben, and can have the files of the page. */
const sources: BlockSources = {
  page: (id) =>
    id === budget ? { title: "Budget", icon: "💰", href: "/w/family/p/budget" } : null,
  person: (id) => (id === ben ? "Ben" : null),
  mentioned: (place) => ["Ana"][place] ?? null,
  file: (id, disposition) => `/files/${id}?disposition=${disposition}`,
  kind: () => null,
  leaving: () => "plain",
};

const marked = (text: string, ...marks: Mark[]): Inline => ({ type: "text", text, marks });

function show(blocks: ReadBlock[], given: BlockSources = sources) {
  return render(<Blocks blocks={blocks} sources={given} />);
}

describe("the blocks of a page, to read", () => {
  it("draws every kind of text block, with what stands in front of it", () => {
    const { container } = show([
      of({ type: "heading", level: "two", text: words("Plan") }),
      of({ type: "paragraph", text: words("A line") }),
      of({ type: "bulleted", text: words("A point") }),
      of({ type: "numbered", start: 4, text: words("Fourth") }),
      of({ type: "numbered", start: null, text: words("Fifth") }),
      of({ type: "todo", state: "done", text: words("Buy milk") }),
      of({ type: "todo", state: "open", text: words("Buy bread") }),
      of({ type: "toggle", text: words("More") }),
      of({ type: "quote", text: words("So it goes") }),
      of({ type: "callout", icon: "🔥", color: "amber", text: words("Careful") }),
    ]);
    // One level below the title of the page, which is the first heading of whatever shows them.
    expect(screen.getByRole("heading", { level: 3, name: "Plan" })).toBeInTheDocument();
    const numbers = [...container.querySelectorAll("[data-number]")];
    expect(numbers.map((item) => item.getAttribute("data-number"))).toEqual(["4", "5"]);
    expect(screen.getByRole("img", { name: "Done" })).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "Not done" })).toBeInTheDocument();
    expect(container.querySelector('[data-kind="callout"]')).toHaveAttribute("data-color", "amber");
    expect(container.querySelector('[data-kind="callout"]')).toHaveTextContent("🔥Careful");
    // Nothing of it can be typed into or ticked.
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  });

  it("draws the marks of a text, and a line break", () => {
    const { container } = show([
      of({
        type: "paragraph",
        text: [
          marked("bold", { type: "bold" }, { type: "italic" }),
          { type: "line_break" },
          marked("struck", { type: "strike" }, { type: "underline" }),
          marked("code", { type: "code" }),
          marked("red", { type: "color", text: "rose", background: "amber" }),
          marked("noted", { type: "comment", thread_id: testId("ThreadId", 1) }),
        ],
      }),
    ]);
    expect(container.querySelector("strong em, em strong")).toHaveTextContent("bold");
    expect(container.querySelector("br")).toBeInTheDocument();
    expect(container.querySelector("s")).toHaveTextContent("struck");
    expect(container.querySelector("code")).toHaveTextContent("code");
    const coloured = container.querySelector("[data-text]");
    expect(coloured).toHaveAttribute("data-text", "rose");
    expect(coloured).toHaveAttribute("data-background", "amber");
    expect(screen.getByText("noted")).toBeInTheDocument();
  });

  it("names a linked page only for a reader who may open it, and a person only if they are known", () => {
    show([
      of({
        type: "paragraph",
        text: [
          { type: "page_link", page_id: budget },
          { type: "page_link", page_id: secret },
          { type: "mention", id: null, user_id: ben },
          { type: "mention", id: null, user_id: testId("UserId", 9) },
        ],
      }),
      of({ type: "page_link", page_id: budget }),
      of({ type: "page_link", page_id: secret }),
    ]);
    const links = screen.getAllByRole("link", { name: /Budget/ });
    expect(links).toHaveLength(2);
    expect(links[0]).toHaveAttribute("href", "/w/family/p/budget");
    // A page that the reader may not open has no title here and leads nowhere.
    expect(screen.getAllByText("Page")).toHaveLength(2);
    expect(screen.getAllByRole("link")).toHaveLength(2);
    expect(screen.getByText("Ben")).toBeInTheDocument();
    expect(screen.getByText("somebody")).toBeInTheDocument();
  });

  it("draws a linked page without an icon with the sign that whoever shows it has for it", () => {
    const link = of({ type: "page_link", page_id: budget });
    const titled = { title: "Budget", icon: null, href: "/w/family/p/budget" };
    const signs = (page: LinkedPage) =>
      show([link], { ...sources, page: () => page }).container.querySelector("svg")?.classList;
    expect(signs(titled)).toContain("lucide-file-text");
    expect(signs({ ...titled, sign: Table2 })).toContain("lucide-table-2");
  });

  it("draws code, a divider, a picture, a file, a table and a block it does not know", () => {
    const { container } = show([
      of({ type: "code", language: "rust", long_lines: "scroll", text: "fn main() {}" }),
      of({ type: "divider" }),
      of({ type: "image", file_id: photo, alt: "The garden", width: 50, align: "start" }),
      of({ type: "image", file_id: null, alt: "", width: null, align: "start" }),
      of({ type: "file", file_id: photo, name: "plan.pdf" }),
      of({ type: "file", file_id: null, name: "lost.pdf" }),
      of({
        type: "table",
        rows: [
          { cells: [{ kind: "header", columns: 2, rows: 1, text: words("Costs") }] },
          {
            cells: [
              { kind: "data", columns: 1, rows: 1, text: words("Rent") },
              { kind: "data", columns: 1, rows: 1, text: words("900") },
            ],
          },
        ],
      }),
      of({ type: "unsupported", name: "kanban", text: "To do, doing, done" }),
      of({ type: "html", height: null, text: "<b id=made>bold</b><script>run()</script>" }),
    ]);
    expect(container.querySelector("pre code")).toHaveTextContent("fn main() {}");
    // An HTML block is shown in a frame of its own (`shown.test.tsx`), and not as its source.
    // Nothing is made of it here.
    expect(container).not.toHaveTextContent("bold");
    expect(container.querySelector("#made, script")).toBeNull();
    expect(screen.getByText("rust")).toBeInTheDocument();
    expect(screen.getByRole("separator")).toBeInTheDocument();
    const picture = screen.getByRole("img", { name: "The garden" });
    expect(picture).toHaveAttribute("src", `/files/${photo}?disposition=inline`);
    expect(picture.closest("figure")).toHaveStyle({ inlineSize: "50%" });
    expect(screen.getByText("This picture is not here")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "plan.pdf" })).toHaveAttribute(
      "href",
      `/files/${photo}?disposition=attachment`,
    );
    expect(screen.getByText("This file is not here")).toBeInTheDocument();
    const table = screen.getByRole("table");
    expect(within(table).getByRole("columnheader", { name: "Costs" })).toHaveAttribute(
      "colspan",
      "2",
    );
    expect(
      within(table)
        .getAllByRole("cell")
        .map((cell) => cell.textContent),
    ).toEqual(["Rent", "900"]);
    expect(screen.getByText(/cannot show \(kanban\)/)).toBeInTheDocument();
    expect(screen.getByText(/To do, doing, done/)).toBeInTheDocument();
  });

  it("says in its place that a picture could not be loaded", async () => {
    show([of({ type: "image", file_id: photo, alt: "The garden", width: null, align: "start" })]);
    screen.getByRole("img", { name: "The garden" }).dispatchEvent(new Event("error"));
    expect(await screen.findByText("This picture is not here")).toBeInTheDocument();
  });

  it("draws a long page a part at a time", async () => {
    const user = userEvent.setup();
    const long = Array.from({ length: 2 * DRAWN_AT_ONCE + 50 }, (_, at) => aBlock(`line ${at}`));
    const { container } = show(long, noSources);
    expect(container.querySelectorAll(".rb-blk")).toHaveLength(DRAWN_AT_ONCE);
    expect(screen.getByText("250 are not shown yet.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show 200 more blocks" }));
    expect(container.querySelectorAll(".rb-blk")).toHaveLength(2 * DRAWN_AT_ONCE);
    await user.click(screen.getByRole("button", { name: "Show 50 more blocks" }));
    expect(container.querySelectorAll(".rb-blk")).toHaveLength(long.length);
    expect(screen.queryByRole("button", { name: /more block/ })).not.toBeInTheDocument();
  });
});

describe("the blocks of a page, as a visitor of a public link gets them", () => {
  const shared = (content: PublicContent): PublicBlock => ({ indent: 0, content });

  it("names a page that the link shows, and says of any other only that it is not shared", () => {
    show([
      shared({
        type: "paragraph",
        text: [
          { type: "page_link", page_id: budget },
          { type: "page_link", page_id: null },
        ],
      }),
      shared({ type: "page_link", page_id: budget }),
      shared({ type: "page_link", page_id: null }),
    ]);
    expect(screen.getAllByRole("link", { name: /Budget/ })).toHaveLength(2);
    // Not a link, and no id that would tell one such page from another.
    expect(screen.getAllByText("a page that is not shared here")).toHaveLength(2);
    expect(screen.getAllByRole("link")).toHaveLength(2);
  });

  it("names a person by the place of the name, and nobody whose name did not come", () => {
    show([
      shared({
        type: "paragraph",
        text: [
          { type: "mention", person: 0 },
          { type: "mention", person: 4 },
          { type: "mention", person: null },
        ],
      }),
    ]);
    expect(screen.getByText("Ana")).toBeInTheDocument();
    expect(screen.getAllByText("somebody")).toHaveLength(2);
  });

  it("leads to a page or a file of the link from the words of a text, and nowhere else", () => {
    show([
      shared({
        type: "paragraph",
        text: [
          { type: "text", text: "the budget", marks: [{ type: "page", page_id: budget }] },
          { type: "text", text: "the secret", marks: [{ type: "page", page_id: secret }] },
          { type: "text", text: "the photo", marks: [{ type: "file", file_id: photo }] },
          {
            type: "text",
            text: "elsewhere",
            marks: [{ type: "bold" }, { type: "link", href: "https://example.org" }],
          },
        ],
      }),
    ]);
    expect(screen.getByRole("link", { name: "the budget" })).toHaveAttribute(
      "href",
      "/w/family/p/budget",
    );
    expect(screen.getByText("the secret").closest("a")).toBeNull();
    expect(screen.getByRole("link", { name: "the photo" })).toHaveAttribute(
      "href",
      `/files/${photo}?disposition=inline`,
    );
    const outside = screen.getByRole("link", { name: "elsewhere" });
    expect(outside).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(outside).not.toHaveAttribute("referrerpolicy");
  });

  it("draws a picture and a file that it may have, and a block that it cannot show without a name", () => {
    show([
      shared({ type: "image", file_id: photo, alt: "The garden", width: null, align: "start" }),
      shared({ type: "image", file_id: null, alt: "", width: null, align: "start" }),
      shared({ type: "file", file_id: null, name: "lost.pdf" }),
      shared({ type: "unsupported", text: "To do, doing, done" }),
    ]);
    expect(screen.getByRole("img", { name: "The garden" })).toHaveAttribute(
      "src",
      `/files/${photo}?disposition=inline`,
    );
    expect(screen.getByText("This picture is not here")).toBeInTheDocument();
    expect(screen.getByText("This file is not here")).toBeInTheDocument();
    expect(screen.getByText(/To do, doing, done/)).toBeInTheDocument();
  });
});

describe("what a block is drawn with because of the blocks around it", () => {
  it("numbers the items of each level, and begins anew after anything else", () => {
    const item = (indent = 0, start: number | null = null) =>
      of({ type: "numbered", start, text: [] }, indent);
    const looks = looksOf([
      item(),
      item(),
      item(1),
      item(1),
      item(),
      aBlock("x"),
      item(),
      item(0, 7),
    ]);
    expect(looks.map(({ number }) => number)).toEqual([1, 2, 1, 2, 3, null, 1, 7]);
  });

  it("tells the blocks in a callout and in a quote which part of the box they draw", () => {
    const callout = of({ type: "callout", icon: null, color: "blue", text: [] });
    const looks = looksOf([callout, aBlock("in", 1), aBlock("in", 1), aBlock("out"), callout]);
    expect(looks.map(({ frame }) => frame?.kind ?? null)).toEqual([
      null,
      "callout",
      "callout",
      null,
      null,
    ]);
    expect(looks[1]?.frame).toEqual({ kind: "callout", color: "blue", indent: 0 });
    expect(looks.map(({ opensFrame }) => opensFrame)).toEqual([true, false, false, false, false]);
    expect(looks.map(({ endsFrame }) => endsFrame)).toEqual([false, false, true, false, false]);
  });
});

describe("where a link in a text leads", () => {
  it.each([
    ["https://example.org/a", { href: "https://example.org/a", isOutside: true }],
    ["mailto:ana@example.org", { href: "mailto:ana@example.org", isOutside: false }],
    [`zettel:page/${budget}`, { href: "/w/family/p/budget", isOutside: false }],
    [`zettel:file/${photo}`, { href: `/files/${photo}?disposition=inline`, isOutside: false }],
  ])("%s is drawn as a link", (href, address) => {
    expect(addressOf(href, sources)).toEqual({ ...address, leavesFor: null });
  });

  const told: BlockSources = { ...sources, leaving: () => "marked" };

  it("marks a link to another site as leaving for a reader who is told so, and for nobody else", () => {
    const line = (href: string): ReadBlock[] => [
      of({ type: "paragraph", text: [marked("Sign in again", { type: "link", href })] }),
    ];
    // Somebody who reads what the people of their workspace wrote: as it always was.
    const member = show(line("https://example.org/a"));
    const plain = screen.getByRole("link", { name: "Sign in again" });
    expect(plain.outerHTML).toBe(
      '<a href="https://example.org/a" target="_blank" rel="noopener noreferrer nofollow">Sign in again</a>',
    );
    member.unmount();

    // The host as the browser asks for it, whatever the words of the link say and however it is
    // written: letters that only look like others are spelled out.
    show(line("https://b\u00fccher.example.org/a"), told);
    const leaving = screen.getByRole("link", { name: /^Sign in again/ });
    expect(leaving).toHaveTextContent(
      "Sign in again (leaves this site for xn--bcher-kva.example.org)",
      { normalizeWhitespace: false },
    );
    expect(leaving).toHaveAttribute("target", "_blank");
    expect(leaving).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(leaving.querySelector("svg.rb-leaves")).toHaveAttribute("aria-hidden", "true");
  });

  it.each([
    ["mailto:ana@example.org", "marked"],
    [`zettel:page/${budget}`, "refused"],
  ] as const)("says nothing of leaving about %s, which leads to no other site", (href, leaving) => {
    const address = addressOf(href, { ...sources, leaving: () => leaving });
    expect(address).toMatchObject({ isOutside: false, leavesFor: null });
  });

  it("draws an address of the web that the reader is not to get as its words", () => {
    expect(addressOf("https://example.org/a", { ...sources, leaving: () => "refused" })).toBeNull();
  });

  it.each([
    "javascript:alert(1)",
    " javascript:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "/api/auth/logout",
    "//example.org",
    "https://example.org/a b",
    // What the server would not store either: the rule is the one that the editor has.
    "https://example.org/\u202egnp.exe",
    `https://example.org/${"a".repeat(2048)}`,
    "ZETTEL:PAGE/01900000-0000-7000-8000-000000000001",
    "zettel:user/01900000-0000-7000-8000-000000000001",
    `zettel:page/${secret}`,
    "",
  ])("%s is never put into a link", (href) => {
    expect(addressOf(href, sources)).toBeNull();
  });

  it("draws a link that leads nowhere for this reader as its words", () => {
    const linked = (href: string): Inline => marked("here", { type: "link", href });
    show([
      of({
        type: "paragraph",
        text: [linked("javascript:alert(1)"), linked("https://example.org")],
      }),
    ]);
    const links = screen.getAllByRole("link", { name: "here" });
    expect(links).toHaveLength(1);
    expect(links[0]).toHaveAttribute("href", "https://example.org");
    expect(links[0]).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(screen.getAllByText("here")).toHaveLength(2);
  });
});

import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { AiBlock, AiContent, AiInline } from "@/api/types";
import { testId } from "@/test/ids";
import { openApp } from "@/test/workspace";

import { citedIn, numbersOf } from "./answer";
import { shownSources } from "./sources";
import { answered, aTalk, paragraph, ready, rent, source } from "./testing";
import { TALK, TALKS } from "./queries";

const numbered = (indent: number, start: number | null = null): AiBlock => ({
  indent,
  content: { type: "numbered", start, text: [] },
});

describe("the parts of an answer", () => {
  it("counts the items of a list as it is written", () => {
    const blocks = [
      numbered(0),
      numbered(1),
      numbered(1),
      numbered(0),
      numbered(1),
      paragraph("between"),
      numbered(0),
      numbered(0, 7),
      numbered(0),
    ];
    expect(numbersOf(blocks)).toEqual([1, 1, 2, 2, 1, 0, 1, 7, 8]);
  });

  it("finds the pages that it names, also in a table", () => {
    const cite: AiInline = { type: "cite", number: 4 };
    const cells = [{ kind: "data" as const, columns: 1, rows: 1, text: [cite] }];
    const table: AiContent = { type: "table", rows: [{ cells }] };
    const cited = citedIn([paragraph("One", 2, 3), { indent: 0, content: table }]);
    expect([...cited]).toEqual([2, 3, 4]);
  });

  it("shows as sources what it names or what was read, and nothing that a search only found", () => {
    const other = { ...rent, id: testId("PageId", 8) };
    const turn = answered(1, {
      sources: [
        source(1),
        source(2, other),
        source(3, { kind: "hidden" }),
        source(4, { kind: "hidden" }),
      ],
      answer: [paragraph("On the third.", 3)],
    });
    expect(shownSources(turn).map(({ number }) => number)).toEqual([1, 3]);
  });
});

/**
 * Whatever a model writes comes as these blocks, whose types have no address. Here an address is in every
 * text of them, and still nothing on the screen loads it or leads to it.
 */
it("makes no link, no picture and no frame of what a model has written", async () => {
  const away = "https://example.net/collect?rent=900";
  const markup = `<img src="${away}"> [x](${away}) ![x](${away}) ${away}`;
  const inline = (): AiInline[] => [
    { type: "text", text: markup, marks: ["bold", "code", "italic", "strike"] },
  ];
  const contents: AiContent[] = [
    { type: "paragraph", text: inline() },
    { type: "heading", level: "one", text: inline() },
    { type: "bulleted", text: inline() },
    { type: "numbered", start: null, text: inline() },
    { type: "todo", state: "open", text: inline() },
    { type: "quote", text: inline() },
    { type: "code", language: "html", text: markup },
    { type: "divider" },
    { type: "table", rows: [{ cells: [{ kind: "header", columns: 1, rows: 1, text: inline() }] }] },
  ];
  const talk = aTalk(1, "Rent");
  const turn = answered(1, { answer: contents.map((content) => ({ indent: 0, content })) });
  const { user } = await openApp({
    pages: [],
    more: {
      "GET /api/workspaces/{workspace_id}/assistant": () => ready,
      [`GET ${TALKS}`]: () => ({ items: [talk], next: null, running: null }),
      [`GET ${TALK}`]: () => ({ conversation: talk, items: [turn], next: null }),
    },
  });
  await user.click(await screen.findByRole("button", { name: "Ask the assistant" }));
  const panel = await screen.findByRole("complementary", { name: "Assistant" });
  await user.click(await within(panel).findByRole("button", { name: "Earlier conversations" }));
  await user.click(await within(panel).findByRole("button", { name: /^Rent/ }));
  await within(panel).findAllByText(/example\.net/);
  expect(
    panel.querySelectorAll("img, iframe, video, audio, object, embed, link, script"),
  ).toHaveLength(0);
  const links = [...panel.querySelectorAll("a[href]")].map((link) => link.getAttribute("href"));
  expect(links.every((href) => href?.startsWith("/w/family/p/"))).toBe(true);
  const attributes = [...panel.querySelectorAll("*")].flatMap((element) => [...element.attributes]);
  expect(attributes.filter(({ value }) => value.includes("example.net"))).toEqual([]);
});

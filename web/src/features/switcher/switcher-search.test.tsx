import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SearchRequest, SearchResponse } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { holdClock, passes } from "@/test/rest";
import { aHit, found, parts } from "@/test/search";
import { addressOf, W } from "@/test/workspace";

import { openTitles } from "./open-titles";
import { highlighted, openSwitcher, options, packing, pages } from "./screen-testing";
import { fakeTitleIndex, noTitleIndex } from "./testing";

vi.mock(import("./open-titles"));

beforeEach(() => {
  vi.mocked(openTitles).mockImplementation(fakeTitleIndex);
});

const SEARCH = `POST ${W}/search`;
const leave = aNode(21, { title: "Annual leave" });
const minutes = aNode(22, { title: "Minutes of May" });
const recipes = { id: testId("TagId", 1), name: "recipes", color: "green" as const };
const inText = () => screen.findByRole("group", { name: "Pages" });

/** The switcher on a server that finds `hits` in the text of pages, and says what it was asked. */
async function searching(
  answer: (asked: SearchRequest) => SearchResponse | Promise<SearchResponse>,
) {
  const asked: SearchRequest[] = [];
  const app = await openSwitcher({
    more: {
      [SEARCH]: ({ body }) => {
        asked.push(body);
        return answer(body);
      },
      [`GET ${W}/tags`]: () => listOf([recipes]),
    },
  });
  return { ...app, asked };
}

describe("what the server finds in the text of pages", () => {
  it("is listed below the pages found by title, in one list with them", async () => {
    const { user, asked } = await searching(() => found([aHit(minutes), aHit(packing)]));
    // At once: typed slowly enough, it is searched before the last letter too.
    await user.paste("pack");
    // The page that was found by its title is not listed again.
    await waitFor(async () =>
      expect(within(await inText()).getAllByRole("option")).toHaveLength(2),
    );
    expect(options().map((text) => text.slice(0, 12))).toEqual(["Packing list", "Minutes of M"]);
    expect(highlighted()).toContain("Packing list");
    expect(asked.at(-1)).toMatchObject({ text: "pack", typing: "in_progress", tag_ids: [] });
  });

  it("shows where a page is, what was found in it, and why it is listed", async () => {
    const hit = aHit(leave, {
      title_parts: parts("Annual leave"),
      found_as: parts("[Vacation]"),
      path: [
        { step: "space", name: "People" },
        { step: "hidden" },
        { step: "page", title: "Rules" },
      ],
      snippet: {
        parts: parts("book your [vacation] two weeks ahead"),
        start: "cut",
        end: "cut",
        heading: null,
      },
      reason: { why: "without", words: ["policy"] },
    });
    const { user } = await searching(() => found([hit]));
    await user.keyboard("vacation policy");
    const row = await screen.findByRole("option", { name: /Without “policy”/ });
    expect(row).toHaveTextContent("Annual leave also Vacation");
    // A page above it that she may not open is three dots: something is there, and not what.
    expect(row).toHaveTextContent("People / … / Rules");
    expect(row).toHaveTextContent("… book your vacation two weeks ahead …");
    expect(row).toHaveTextContent("Without “policy”");
    expect([...row.querySelectorAll("mark")].map((mark) => mark.textContent)).toEqual([
      "Vacation",
      "vacation",
    ]);
  });

  it("says how the server read a word that it did not find as typed", async () => {
    const hit = aHit(leave, { reason: { why: "respelled" } });
    const { user } = await searching(() =>
      found([hit], { read_as: [{ typed: "anual", words: ["annual"] }] }),
    );
    await user.keyboard("anual");
    expect(await screen.findByText("Read “anual” as “annual”.")).toBeVisible();
    expect(within(await inText()).getByRole("option")).toHaveTextContent(
      "Found with another spelling",
    );
  });

  it("is opened by Enter when no title was found, also when Enter comes before the answer", async () => {
    let answer: (response: SearchResponse) => void = () => undefined;
    const { user, router, asked } = await searching(
      () =>
        new Promise<SearchResponse>((resolve) => {
          answer = resolve;
        }),
    );
    await user.keyboard("vacation{Enter}");
    // Whoever types slowly is asked about before the last letter too.
    await waitFor(() => expect(asked.at(-1)?.text).toBe("vacation"));
    expect(router.state.location.pathname).toBe("/w/family");
    answer(found([aHit(leave), aHit(minutes)]));
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(leave)));
  });

  it("leaves the selected row where it is when its answer arrives late", async () => {
    let answer: (response: SearchResponse) => void = () => undefined;
    const { user, asked } = await searching(
      () =>
        new Promise<SearchResponse>((resolve) => {
          answer = resolve;
        }),
    );
    await user.keyboard("pack");
    await screen.findByRole("option", { name: /Packing list/ });
    const before = screen.getAllByRole("option").map((option) => option.textContent);
    await waitFor(() => expect(asked.at(-1)?.text).toBe("pack"));
    answer(found([aHit(minutes)]));
    await inText();
    expect(highlighted()).toContain("Packing list");
    const after = screen.getAllByRole("option").map((option) => option.textContent);
    expect(after.slice(0, before.length)).toEqual(before);
  });

  it("asks nothing while an input method puts a word together", async () => {
    const { user, box, asked } = await searching(() => found([]));
    holdClock();
    fireEvent.compositionStart(box);
    await user.keyboard("tang");
    // Longer than the moment after which a question is sent.
    await passes(150);
    expect(asked).toEqual([]);
    fireEvent.compositionEnd(box);
    await waitFor(() => expect(asked.map(({ text }) => text)).toEqual(["tang"]));
  });
});

describe("what the list says about itself", () => {
  it("that the server could not answer, while pages found by title still open", async () => {
    const { user, router } = await openSwitcher({
      more: { [SEARCH]: () => apiFailure("unavailable") },
    });
    await user.keyboard("pack");
    expect(await screen.findByText("The server cannot search right now.")).toBeVisible();
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(packing)));
  });

  it("that the server has not read every page yet", async () => {
    const { user } = await searching(() =>
      found([aHit(minutes)], { index: { index: "building" } }),
    );
    await user.keyboard("minutes");
    expect(await screen.findByText(/still reading the text of pages/)).toBeVisible();
  });

  it("that nothing was found, only once the server has said so too", async () => {
    const { user } = await searching(() => found([]));
    await user.keyboard("zzzz");
    expect(await screen.findByText("Nothing found for “zzzz”.")).toBeVisible();
  });

  it("that titles cannot be searched here, while the text of pages still is", async () => {
    vi.mocked(openTitles).mockImplementation(noTitleIndex);
    const { user } = await searching(() => found([aHit(packing)]));
    await user.keyboard("pack");
    expect(await screen.findByText(/Titles cannot be searched in this browser/)).toBeVisible();
    expect(within(await inText()).getByRole("option")).toHaveTextContent("Packing list");
    await waitFor(() => expect(highlighted()).toContain("Packing list"));
  });
});

describe("the filters under the box", () => {
  const filters = () => screen.getByRole("group", { name: "Filters" });
  const chips = () =>
    within(filters())
      .getAllByRole("button", { name: /^Remove filter/ })
      .map((button) => button.getAttribute("aria-label"));

  it("begin with a button, which writes the filter's name and offers what it can be", async () => {
    const { user, box, asked } = await searching(() => found([aHit(leave)]));
    await user.keyboard("leave");
    await user.click(within(filters()).getByRole("button", { name: "Tag filter" }));
    expect(box).toHaveValue("leave tag:");
    expect(box).toHaveFocus();
    const offered = await screen.findByRole("group", { name: "Tags" });
    expect(within(offered).getByRole("option")).toHaveTextContent("recipes");
    await waitFor(() => expect(highlighted()).toBe("recipes"));

    await user.keyboard("{Enter}");
    expect(chips()).toEqual(["Remove filter: Tag: recipes"]);
    expect(box).toHaveValue("leave ");
    await waitFor(() =>
      expect(asked.at(-1)).toMatchObject({
        text: "leave",
        tag_ids: [recipes.id],
      }),
    );
    // Everything listed is the server's now, under one heading.
    const results = await screen.findByRole("group", { name: "Results" });
    expect(within(results).getByRole("option")).toHaveTextContent("Annual leave");
    expect(screen.queryByRole("group", { name: "Pages" })).not.toBeInTheDocument();
  });

  it("are read from what is typed, and list a tag's pages without any words", async () => {
    const { user, box, asked } = await searching(() => found([aHit(minutes), aHit(leave)]));
    await user.keyboard("tag:recipes ");
    await waitFor(() => expect(chips()).toEqual(["Remove filter: Tag: recipes"]));
    expect(box).toHaveValue("");
    await waitFor(() => expect(asked.at(-1)).toMatchObject({ text: "", sort: "edited_newest" }));
    expect(await screen.findAllByRole("option")).toHaveLength(2);
  });

  it("are taken back by Backspace in the empty box, by their button, and by Escape", async () => {
    const { user, box } = await searching(() => found([]));
    await user.keyboard("title: edited:week ");
    await waitFor(() => expect(chips()).toHaveLength(2));
    await user.keyboard("{Backspace}");
    expect(chips()).toEqual(["Remove filter: Titles only"]);
    await user.click(screen.getByRole("button", { name: "Remove filter: Titles only" }));
    expect(within(filters()).queryByRole("button", { name: /^Remove filter/ })).toBeNull();
    expect(box).toHaveFocus();

    await user.keyboard("edited:today ");
    await waitFor(() => expect(chips()).toHaveLength(1));
    await user.keyboard("{Escape}");
    expect(within(filters()).queryByRole("button", { name: /^Remove filter/ })).toBeNull();
    expect(box).toBeInTheDocument();
  });

  it("are taken back one thing at a time by Escape: the one being typed, the words, the rest", async () => {
    const { user, box } = await searching(() => found([]));
    await user.keyboard("edited:week quarterly numbers");
    await waitFor(() => expect(chips()).toHaveLength(1));
    await user.click(within(filters()).getByRole("button", { name: "Tag filter" }));
    expect(box).toHaveValue("quarterly numbers tag:");
    // The words are hers, and only the filter she just began goes.
    await user.keyboard("{Escape}");
    expect(box).toHaveValue("quarterly numbers ");
    expect(chips()).toHaveLength(1);
    await user.keyboard("{Escape}");
    expect(box).toHaveValue("");
    expect(chips()).toHaveLength(1);
    await user.keyboard("{Escape}");
    expect(within(filters()).queryByRole("button", { name: /^Remove filter/ })).toBeNull();
    expect(box).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
  });

  it("leave the caret where they were written, between two words", async () => {
    const { user, box } = await searching(() => found([]));
    await user.keyboard("garden plan");
    if (!(box instanceof HTMLInputElement)) throw new Error("the box is no input");
    box.setSelectionRange(7, 7);
    await user.keyboard("tag:recipes ");
    await waitFor(() => expect(chips()).toEqual(["Remove filter: Tag: recipes"]));
    expect(box).toHaveValue("garden plan");
    expect([box.selectionStart, box.selectionEnd]).toEqual([7, 7]);
    await user.keyboard("big ");
    expect(box).toHaveValue("garden big plan");
  });

  it("say so when one that was written is not understood, and search it as words", async () => {
    const { user, box, asked } = await searching(() => found([]));
    await user.keyboard("tag:nothing soup");
    expect(
      await screen.findByText(/^No tag called “nothing”, so “tag:nothing” is searched as words\./),
    ).toBeVisible();
    expect(box).toHaveValue("tag:nothing soup");
    await waitFor(() =>
      expect(asked.at(-1)).toMatchObject({ text: "tag:nothing soup", tag_ids: [] }),
    );
  });

  it("are never searched as words while the tags are on their way, and Enter waits for them", async () => {
    let arrive: (tags: (typeof recipes)[]) => void = () => undefined;
    const asked: SearchRequest[] = [];
    const { user, router } = await openSwitcher({
      more: {
        [SEARCH]: ({ body }) => {
          asked.push(body);
          return found(body.tag_ids.length > 0 ? [aHit(leave)] : [aHit(minutes)]);
        },
        [`GET ${W}/tags`]: () =>
          new Promise<(typeof recipes)[]>((resolve) => {
            arrive = resolve;
          }).then(listOf),
        // The page that opens at the end is not in the tree, which asks for it.
        [`GET ${W}/pages`]: () => listOf([]),
      },
    });
    holdClock();
    // At once: typed slowly enough, "ta" is searched as a word before it is a filter.
    await user.paste("tag:recipes zebra");
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Loading the tags…")).toBeVisible();
    // Longer than the moment after which a question is sent.
    await passes(150);
    expect(asked).toEqual([]);
    expect(router.state.location.pathname).toBe("/w/family");
    arrive([recipes]);
    // The page that the search with the filter finds, and not the one that the words alone would.
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(leave)));
    expect(asked.map(({ text, tag_ids }) => [text, tag_ids.length])).toEqual([["zebra", 1]]);
  });

  it("can be dropped where nothing is found with them", async () => {
    const { user, asked } = await searching(({ title_only }) =>
      found(title_only ? [] : [aHit(leave)]),
    );
    await user.keyboard("title:leave");
    expect(await screen.findByText("No page with these filters has “leave”.")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Search without filters" }));
    await waitFor(() => expect(asked.at(-1)).toMatchObject({ title_only: false }));
    expect(within(await inText()).getByRole("option")).toHaveTextContent("Annual leave");
  });

  it("are dropped by a button that no similar page moves", async () => {
    const like = aHit(leave, { reason: { why: "by_meaning" }, certainty: "guessed" });
    const { user } = await searching(({ typing }) =>
      typing === "complete"
        ? found([], { meaning: "ready", similar: [like] })
        : found([], { meaning: "not_asked" }),
    );
    await user.keyboard("edited:week leave");
    const button = await screen.findByRole("button", { name: "Search without filters" });
    const similar = await screen.findByRole("group", { name: "Similar pages" });
    expect(screen.getByText("No page with these filters has “leave”.")).toBeVisible();
    // It stands above them.
    const place = button.compareDocumentPosition(similar);
    expect(place & Node.DOCUMENT_POSITION_FOLLOWING).not.toBe(0);
    expect(button).toBeVisible();
  });

  it("are named one by one where nothing is found with several", async () => {
    const { user } = await searching(({ title_only, edited_from }) =>
      found(title_only && edited_from !== undefined ? [] : [aHit(leave)]),
    );
    await user.keyboard("title: edited:week leave");
    expect(await screen.findByText("No page with these filters has “leave”.")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Without “Titles only”" }));
    await waitFor(() => expect(chips()).toHaveLength(1));
    expect(await screen.findByRole("option", { name: /^Annual leave/ })).toBeVisible();
  });

  it("offer the open page first when it has pages below it, and are not there for actions", async () => {
    const { user } = await openSwitcher({ pages, at: addressOf(pages[0] ?? packing) });
    const [first] = within(filters()).getAllByRole("button");
    expect(first).toHaveTextContent("Below this page");
    await user.keyboard(">");
    await waitFor(() => expect(screen.queryByRole("group", { name: "Filters" })).toBeNull());
  });
});

import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { aPageVersion } from "@/test/history";
import { testId } from "@/test/ids";
import { aSpace } from "@/test/pages";

import {
  asText,
  BODY,
  EMPTY_PAGE,
  family,
  FIRST,
  keptDraft,
  later,
  onPage,
  open,
  PAGES,
  READ,
  refused,
  saveButton,
  serve,
  SPACES,
} from "./capture-setup";

const first = testId("PageId", FIRST);
const page = { workspace_id: family.id, page_id: first };
const saved = () => screen.findByRole("status");
const lost = (): never => {
  throw new TypeError("Failed to fetch");
};
const WAITS = "The page was made, but its text may not be in it yet. Save again to put it there.";
/** The first text is in the page after all, though nobody heard of it. */
const arrived = () => ({
  version: aPageVersion("2"),
  blocks: onPage("Call the plumber", "Tomorrow"),
});

/** A note whose page was made, and whose text got no answer. The screen is closed after that. */
async function begun(more: MockHandlers = {}) {
  const api = serve([family], { [BODY]: lost, ...more });
  const { user, note, title, unmount } = await open();
  await user.type(note, "Call the plumber{Enter}Tomorrow");
  await user.click(saveButton());
  await refused(WAITS);
  // The page has its title, so that is not to be changed any more.
  expect(title).toBeDisabled();
  expect(title).toHaveValue("Call the plumber");
  expect(keptDraft()).toMatchObject({ begun: { workspace: family.id, page: first } });
  expect(api.calls(READ)).toEqual([]);
  unmount();
  api.mock({ [BODY]: () => ({ version: aPageVersion("1") }) });
  return api;
}

describe("a note whose page was made by an earlier try", () => {
  it("goes into that page while nothing is written in it, and makes no second page", async () => {
    const api = await begun();
    // Also after a reload, and with more text.
    const { user, note, title } = await open();
    // Why the title is held is said again, to whoever comes back to it.
    expect(screen.getByRole("alert")).toHaveTextContent(WAITS);
    expect(title).toBeDisabled();
    await user.type(note, "{Enter}At nine");
    await user.keyboard("{Control>}{Enter}{/Control}");

    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(api.calls(READ)).toEqual([{ path: page, query: {}, body: null }]);
    expect(api.calls(BODY).map(({ path, body }) => ({ path, body }))).toEqual([
      // A page that was made a moment ago is nobody else's: whatever is there gives way.
      { path: page, body: asText("Call the plumber", "Tomorrow") },
      // Later it is the page that was read, and no other, that the text is put into.
      {
        path: page,
        body: { ...asText("Call the plumber", "Tomorrow", "At nine"), expected: EMPTY_PAGE },
      },
    ]);
    expect(title).toBeEnabled();
    expect(title).toHaveValue("");
    expect(keptDraft()).toBeNull();
  });

  it("is saved without another word when its text has arrived after all", async () => {
    const api = await begun({ [READ]: arrived });
    const { user } = await open();
    await user.click(saveButton());
    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(api.calls(BODY)).toHaveLength(1);
    expect(keptDraft()).toBeNull();
  });

  const otherText: MockHandlers = {
    [READ]: () => ({ version: aPageVersion("2"), blocks: onPage("Something else") }),
  };
  const changedJustNow: MockHandlers = { [BODY]: () => apiFailure("body_changed") };

  it.each([
    // Nothing is sent over a text that was read and is another one.
    ["was written in meanwhile", otherText, 1],
    // What is sent names the page that was read, so the server puts it over no other.
    ["is written in at that moment", changedJustNow, 2],
  ] as const)(
    "leaves the page as it is when it %s, and makes a new one the next time",
    async (_, handlers, sent) => {
      const api = await begun();
      api.mock(handlers);
      const { user, note, title } = await open();
      await user.click(saveButton());
      await refused(
        "Not saved. The page “Call the plumber” has another text by now, and was left as it is. Save again to make a new page.",
      );
      expect(api.calls(BODY)).toHaveLength(sent);
      for (const { body } of api.calls(BODY).slice(1)) {
        expect(body).toMatchObject({ expected: EMPTY_PAGE });
      }
      expect(note).toHaveValue("Call the plumber\nTomorrow");
      expect(title).toBeEnabled();
      expect(keptDraft()).toEqual({ title: "", text: "Call the plumber\nTomorrow", begun: null });

      api.mock({ [BODY]: () => ({ version: aPageVersion("3") }) });
      later();
      await user.click(saveButton());
      expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
      expect(api.calls(PAGES)).toHaveLength(2);
      expect(api.calls(BODY).at(-1)).toMatchObject({
        path: { workspace_id: family.id, page_id: testId("PageId", FIRST + 1) },
        body: asText("Call the plumber", "Tomorrow"),
      });
    },
  );

  const GONE =
    "Not saved. The page that was made for this note is gone. Save again to make a new one.";

  it.each(["not_found", "page_trashed", "forbidden"] as const)(
    "makes a new page when the one that was made is gone by then (%s)",
    async (code) => {
      const api = await begun({ [READ]: () => apiFailure(code) });
      const { user, title } = await open();
      await user.click(saveButton());
      await refused(GONE);
      expect(title).toBeEnabled();
      expect(keptDraft()).toEqual({ title: "", text: "Call the plumber\nTomorrow", begun: null });

      later();
      await user.click(saveButton());
      expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
      expect(api.calls(PAGES)).toHaveLength(2);
    },
  );

  it("keeps the page in mind when the server cannot be asked about it", async () => {
    const api = await begun({ [READ]: lost });
    const { user, title } = await open();
    await user.click(saveButton());
    await waitFor(() => expect(api.calls(READ)).toHaveLength(1));
    await refused(WAITS);
    expect(title).toBeDisabled();
    expect(api.calls(BODY)).toHaveLength(1);
    expect(keptDraft()).toMatchObject({ begun: { page: first } });
  });

  it("is not held by a page where the person has no private space any more", async () => {
    const api = await begun({ [READ]: () => apiFailure("forbidden") });
    api.mock({ [SPACES]: () => [aSpace(1)] });
    const { user, title } = await open();
    await screen.findByText("You have no private space in Family, so a note has no place there.");
    // The page needs no place: the server says what became of it.
    expect(saveButton()).toBeEnabled();
    await user.click(saveButton());
    await refused(GONE);
    expect(title).toBeEnabled();
    expect(keptDraft()).toMatchObject({ text: "Call the plumber\nTomorrow", begun: null });
    // From here on it is a note without a place, as any other is there.
    expect(saveButton()).toBeDisabled();
    expect(api.calls(PAGES)).toHaveLength(1);
  });
});

describe("a note that was changed after its text was sent", () => {
  it("is put over what it sent before, in the same page, whichever of that arrived", async () => {
    const api = await begun({ [READ]: arrived });
    // The second text gets no answer either.
    api.mock({ [BODY]: lost });
    const earlier = await open();
    await earlier.user.type(earlier.note, "{Enter}At nine");
    await earlier.user.click(saveButton());
    await waitFor(() => expect(api.calls(BODY)).toHaveLength(2));
    await refused(WAITS);
    expect(api.calls(BODY)[1]?.body).toMatchObject({ expected: aPageVersion("2") });
    earlier.unmount();

    // The page still has the first text, and the note is a third one by now.
    api.mock({ [BODY]: () => ({ version: aPageVersion("3") }) });
    const { user, note } = await open();
    await user.type(note, "{Enter}Sharp");
    await user.click(saveButton());
    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
    expect(api.calls(PAGES)).toHaveLength(1);
    expect(api.calls(BODY).at(-1)).toMatchObject({
      path: page,
      body: {
        ...asText("Call the plumber", "Tomorrow", "At nine", "Sharp"),
        expected: aPageVersion("2"),
      },
    });
    expect(keptDraft()).toBeNull();
  });

  it("empties its page when the text was taken out, and says nothing of a text that stays", async () => {
    const api = await begun({ [READ]: arrived });
    const { user, note } = await open();
    await user.clear(note);
    await user.click(saveButton());
    expect(await saved()).toHaveTextContent("Saved “Call the plumber”.");
    expect(api.calls(BODY).at(-1)).toMatchObject({
      path: page,
      body: { mode: "replace", blocks: [], expected: aPageVersion("2") },
    });
    expect(api.calls(PAGES)).toHaveLength(1);
  });

  it("keeps the last few of the texts that it sent, and no more", async () => {
    const api = serve([family], { [BODY]: lost });
    const { user, note } = await open();
    for (const [at, word] of ["one", "two", "three", "four", "five"].entries()) {
      later();
      await user.type(note, `${word} `);
      await user.click(saveButton());
      await waitFor(() => expect(api.calls(BODY)).toHaveLength(at + 1));
      await waitFor(() => expect(saveButton()).not.toHaveAttribute("aria-busy"));
    }
    expect(keptDraft()).toMatchObject({
      begun: {
        sent: ["one two ", "one two three ", "one two three four ", "one two three four five "],
      },
    });
  });

  it("does not empty a page that somebody else has written in", async () => {
    const api = await begun({
      [READ]: () => ({ version: aPageVersion("2"), blocks: onPage("Something else") }),
    });
    const { user, note } = await open();
    await user.clear(note);
    await user.click(saveButton());
    await refused("has another text by now, and was left as it is.");
    expect(api.calls(BODY)).toHaveLength(1);
  });
});

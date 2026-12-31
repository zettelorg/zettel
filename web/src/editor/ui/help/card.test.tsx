import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { BlockContent, Inline } from "@/api/types";
import { testId } from "@/test/ids";

import { caretAt, closePagesAfterEach, type OpenPage, press } from "../testing";
import { fakeHelp, helpedPage, markWords, paragraph } from "./testing";

closePagesAfterEach();
beforeEach(() => window.localStorage.clear());

const lines = ({ editor }: OpenPage) => editor.state.doc.children.map((node) => node.textContent);

async function openCard(page: OpenPage, words = "Teh plan") {
  const user = userEvent.setup();
  markWords(page, words);
  await user.click(await screen.findByRole("button", { name: "Help" }));
  const card = within(await screen.findByRole("dialog", { name: "Help with the text" }));
  return { user, card };
}

describe("the card", () => {
  const whole = (text: string) => ({ is: "whole", blocks: [paragraph(text, "b0")] }) as const;

  it("takes the keyboard from nobody who types on the page meanwhile", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan", "Else"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Improve writing" }));
    caretAt(page, [1, 4]);
    say({ is: "writing", blocks: [paragraph("The", "b0")] });
    say(whole("The plan"));
    expect(card.getByRole("button", { name: "Replace" })).not.toHaveFocus();
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(lines(page)).toEqual(["Teh plan", "Else"]);
  });

  it("offers to replace a text with a whole suggestion alone", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Improve writing" }));
    say({ is: "ended", blocks: [paragraph("The", "b0")], why: "Stopped." });
    expect(card.queryByRole("button", { name: /^Replace/ })).not.toBeInTheDocument();
    expect(card.getByRole("button", { name: "Copy" })).toBeInTheDocument();
    // A key that was meant for "Stop" puts nothing on the page.
    expect(card.getByRole("group", { name: "The suggestion" })).toHaveFocus();
  });

  describe("where Stop was", () => {
    /** The answer ends while the pointer is on Stop, and "Replace" stands there then. */
    async function endsUnder(pointer: "mouse" | "finger" | "nothing") {
      const { help, say } = fakeHelp();
      const page = helpedPage(["Teh plan"], help);
      const { user, card } = await openCard(page);
      await user.click(card.getByRole("button", { name: "Improve writing" }));
      const stop = card.getByRole("button", { name: "Stop" });
      vi.spyOn(stop, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 10, 60, 30));
      if (pointer === "mouse") await user.hover(stop);
      say(whole("The plan"));
      const target = card.getByRole("button", { name: "Replace" });
      const coords = { clientX: 20, clientY: 20 };
      const keys = pointer === "finger" ? "[TouchA]" : "[MouseLeft]";
      return { page, target, user, press: () => user.pointer({ keys, target, coords }) };
    }

    it("a press of a mouse that is there still is for Stop, and the next one is not", async () => {
      const { page, press: click } = await endsUnder("mouse");
      await click();
      expect(lines(page)).toEqual(["Teh plan"]);
      await click();
      expect(lines(page)).toEqual(["The plan"]);
    });

    it("a mouse that has been elsewhere means what it presses", async () => {
      const { page, user, target, press: click } = await endsUnder("mouse");
      await user.pointer({ target, coords: { clientX: 200, clientY: 200 } });
      await click();
      expect(lines(page)).toEqual(["The plan"]);
    });

    it.each(["finger", "nothing"] as const)("a press counts when %s was on it", async (pointer) => {
      const { page, press: click } = await endsUnder(pointer);
      await click();
      expect(lines(page)).toEqual(["The plan"]);
    });
  });

  it("offers nothing in the place of the text when nothing was said", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Improve writing" }));
    for (const content of [
      { type: "paragraph", text: [{ type: "line_break" }] },
      { type: "heading", level: "one", text: [] },
      { type: "divider" },
    ] satisfies BlockContent[]) {
      say({ is: "whole", blocks: [{ id: null, indent: 0, content }] });
      expect(card.getByRole("alert")).toHaveTextContent("The language model said nothing.");
      expect(card.queryByRole("button", { name: /Replace|Insert|Copy/ })).not.toBeInTheDocument();
    }
  });

  it("is reached from the page with Alt and F10", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan", "Else"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Improve writing" }));
    caretAt(page, [1, 2]);
    say(whole("The plan"));
    expect(card.getByText(/Alt and F10 lead to it/)).toHaveAttribute("role", "status");
    expect(press(page, "Alt-F10")).toBe(true);
    expect(card.getByRole("group", { name: "The suggestion" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(press(page, "Alt-F10")).toBe(false);
  });

  it("leaves the space around the marked words", async () => {
    const { help, asked, say } = fakeHelp();
    const page = helpedPage(["A teh plan now"], help);
    const { user, card } = await openCard(page, " teh plan ");
    await user.click(card.getByRole("button", { name: "Fix spelling and grammar" }));
    expect(asked[0]?.text).toEqual({ blocks: [paragraph("teh plan", "b0")] });
    say(whole("the plan"));
    await user.click(card.getByRole("button", { name: "Replace" }));
    expect(lines(page)).toEqual(["A the plan now"]);
  });

  it("is about the marked words when the marking ends where the next line begins", async () => {
    const { help, asked, say } = fakeHelp();
    const page = helpedPage(["Teh plan", "Else"], help);
    caretAt(page, [0, 0], [1, 0]);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Help" }));
    const card = within(await screen.findByRole("dialog"));
    await user.click(card.getByRole("button", { name: "Fix spelling and grammar" }));
    expect(asked[0]?.text).toEqual({ blocks: [paragraph("Teh plan", "b0")] });
    say(whole("The plan"));
    expect(card.queryByRole("alert")).not.toBeInTheDocument();
    await user.click(card.getByRole("button", { name: "Replace" }));
    expect(lines(page)).toEqual(["The plan", "Else"]);
  });

  it("is about the last press, also while it is open for another one", async () => {
    const { help, asked, leave } = fakeHelp();
    const page = helpedPage(["Teh plan", "Else where"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Improve writing" }));
    const again = await openCard(page, "Else where");
    expect(leave).toHaveBeenCalled();
    await user.click(again.card.getByRole("button", { name: "Improve writing" }));
    expect(asked[1]?.text).toEqual({ blocks: [paragraph("Else where", "b1")] });
  });

  it("forgets typed instructions once they were taken, and not before", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    const field = () => card.getByRole("textbox", { name: /What should be done/ });
    await user.type(field(), "Make it rhyme{Enter}");
    say({ is: "ended", blocks: [], why: "The server cannot be reached. Try again." });
    await user.click(card.getByRole("button", { name: "Ask for something else" }));
    expect(field()).toHaveValue("Make it rhyme");
    await user.type(field(), "{Enter}");
    say(whole("The plan"));
    await user.click(card.getByRole("button", { name: "Ask for something else" }));
    await waitFor(() => expect(field()).toHaveValue(""));
  });

  it("shows and copies what people and pages are called", async () => {
    const { help, say } = fakeHelp();
    const [ana, trip] = [testId("UserId", 1), testId("PageId", 2)];
    const nobody = () => () => undefined;
    const page = helpedPage(["Teh plan"], help, {
      find: (id) => (id === trip ? { id, title: "Trip", icon: null, place: "" } : null),
      subscribe: nobody,
      search: () => [],
      href: () => "/",
      open: () => undefined,
      createSubpage: () => Promise.reject(new Error("none is made here")),
      people: { find: (id) => (id === ana ? "Ana" : null), subscribe: nobody, search: () => [] },
    });
    const { user, card } = await openCard(page);
    const write = vi.spyOn(navigator.clipboard, "writeText");
    await user.click(card.getByRole("button", { name: "Improve writing" }));
    const text: Inline[] = [
      { type: "text", text: "Ask ", marks: [] },
      { type: "mention", id: null, user_id: ana },
      { type: "text", text: " about ", marks: [] },
      { type: "page_link", page_id: trip },
    ];
    const block = { ...paragraph("", "b0"), content: { type: "paragraph", text } } as const;
    say({ is: "whole", blocks: [block] });
    const shown = card.getByRole("group", { name: "The suggestion" });
    expect(shown).toHaveTextContent("Ask @Ana about Trip");
    // Whoever has no mouse scrolls it with the arrows.
    expect(shown).toHaveAttribute("tabindex", "0");
    await user.click(card.getByRole("button", { name: "Copy" }));
    expect(write).toHaveBeenCalledWith("Ask @Ana about Trip");
  });

  it("says that the title goes along, and why nobody could agree", async () => {
    const { help } = fakeHelp({ is: "asks", host: "example.org", model: "large", whose: "" });
    help.agree = () => Promise.reject(new Error("the file did not come"));
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    expect(card.getByText(/the title of this page/)).toBeInTheDocument();
    await user.click(card.getByRole("button", { name: "I agree" }));
    expect(await card.findByRole("alert")).toHaveTextContent("Try again in a moment");
    expect(card.getByRole("button", { name: "I agree" })).toBeEnabled();
    expect(card.getByRole("button", { name: "I agree" })).not.toHaveAttribute("aria-busy", "true");
  });
});

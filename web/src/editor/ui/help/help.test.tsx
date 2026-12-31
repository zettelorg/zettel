import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Inline } from "@/api/types";
import { testId } from "@/test/ids";

import { caretAt, closePagesAfterEach, type OpenPage, typeText } from "../testing";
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

describe("help with marked text", () => {
  it("is asked for by a press, and changes nothing before it is taken", async () => {
    const { help, asked, say } = fakeHelp();
    const page = helpedPage(["Teh plan is good"], help);
    const { user, card } = await openCard(page);
    expect(asked).toHaveLength(0);
    await user.click(card.getByRole("button", { name: "Fix spelling and grammar" }));
    expect(asked[0]?.wish).toEqual({ task: "correct" });
    expect(asked[0]?.text).toEqual({ blocks: [paragraph("Teh plan", "b0")] });
    say({ is: "writing", blocks: [paragraph("The", "b0")] });
    expect(card.getByRole("group", { name: "The suggestion" })).toHaveTextContent("The");
    expect(card.queryByRole("button", { name: "Replace" })).not.toBeInTheDocument();
    say({ is: "whole", blocks: [paragraph("The plan", "b0")] });
    expect(card.getByText("The suggestion is there.")).toHaveAttribute("role", "status");
    expect(lines(page)).toEqual(["Teh plan is good"]);
    // Whoever has waited goes on with Enter.
    expect(card.getByRole("button", { name: "Replace" })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(lines(page)).toEqual(["The plan is good"]);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    act(() => {
      page.editor.commands.undo();
    });
    expect(lines(page)).toEqual(["Teh plan is good"]);
  });

  it("can stand below, be copied, asked for again and thrown away", async () => {
    const { help, asked, say, leave } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    const write = vi.spyOn(navigator.clipboard, "writeText");
    await user.click(card.getByRole("button", { name: "Summarise" }));
    say({ is: "whole", blocks: [paragraph("A plan.")] });
    await user.click(card.getByRole("button", { name: "Copy" }));
    expect(write).toHaveBeenCalledWith("A plan.");
    await user.click(card.getByRole("button", { name: "Try again" }));
    expect(asked).toHaveLength(2);
    say({ is: "whole", blocks: [paragraph("Another plan.")] });
    await user.click(card.getByRole("button", { name: "Insert below" }));
    expect(lines(page)).toEqual(["Teh plan", "Another plan."]);

    const again = await openCard(page);
    await again.user.click(again.card.getByRole("button", { name: "Improve writing" }));
    await again.user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(leave).toHaveBeenCalled();
    expect(lines(page)).toEqual(["Teh plan", "Another plan."]);
    // What it says later is for nobody.
    say({ is: "whole", blocks: [paragraph("Late")] });
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("belongs to the letters that were marked, and says when somebody has changed them", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Fix spelling and grammar" }));
    say({ is: "whole", blocks: [paragraph("The plan", "b0")] });
    // Somebody writes in front of it: it is still the same text.
    act(() => {
      page.editor.view.dispatch(page.editor.state.tr.insertText("Now: ", 1));
    });
    expect(card.queryByRole("alert")).not.toBeInTheDocument();
    act(() => {
      page.editor.view.dispatch(page.editor.state.tr.insertText("big ", 10));
    });
    expect(lines(page)).toEqual(["Now: Teh big plan"]);
    expect(await card.findByRole("alert")).toHaveTextContent("This text was changed");
    await user.click(card.getByRole("button", { name: "Replace all the same" }));
    expect(lines(page)).toEqual(["Now: The plan"]);
  });

  it("keeps the suggestion when the text is gone", async () => {
    const { help, say } = fakeHelp();
    const page = helpedPage(["Teh plan", "Else"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Make shorter" }));
    say({ is: "whole", blocks: [paragraph("Plan")] });
    act(() => {
      page.editor.commands.deleteRange({ from: 1, to: 9 });
    });
    expect(await card.findByRole("alert")).toHaveTextContent("no longer on the page");
    expect(card.queryByRole("button", { name: /^Replace/ })).not.toBeInTheDocument();
    expect(card.getByRole("button", { name: "Copy" })).toBeInTheDocument();
  });

  it("says why there is none, and can be stopped", async () => {
    const { help, asked, say, stop } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Make longer" }));
    await user.click(card.getByRole("button", { name: "Stop" }));
    expect(stop).toHaveBeenCalledOnce();
    say({ is: "ended", blocks: [], why: "Stopped." });
    expect(card.getByRole("alert")).toHaveTextContent("Stopped.");
    expect(card.queryByRole("button", { name: "Replace" })).not.toBeInTheDocument();
    await user.click(card.getByRole("button", { name: "Try again" }));
    expect(asked).toHaveLength(2);
  });

  it("keeps what somebody has typed until it was asked for", async () => {
    const { help, asked } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    await user.type(card.getByRole("textbox", { name: /What should be done/ }), "Make it rhyme");
    await user.keyboard("{Escape}");
    const again = await openCard(page);
    const field = again.card.getByRole("textbox", { name: /What should be done/ });
    expect(field).toHaveValue("Make it rhyme");
    await again.user.type(field, "{Enter}");
    expect(asked[0]?.wish).toEqual({ task: "own", instruction: "Make it rhyme" });
  });

  it("translates into a language that is typed", async () => {
    const { help, asked } = fakeHelp();
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    await user.click(card.getByRole("button", { name: "Translate…" }));
    await user.type(card.getByRole("textbox", { name: "Into which language?" }), "French{Enter}");
    expect(asked[0]?.wish).toEqual({ task: "translate", language: "French" });
  });

  it("asks first whether the text may go where it goes", async () => {
    const { help, asked } = fakeHelp({
      is: "asks",
      host: "example.org",
      model: "large",
      whose: "",
    });
    const page = helpedPage(["Teh plan"], help);
    const { user, card } = await openCard(page);
    expect(card.getByText(/goes to example\.org/)).toBeInTheDocument();
    expect(card.queryByRole("textbox")).not.toBeInTheDocument();
    await user.click(card.getByRole("button", { name: "I agree" }));
    expect(await card.findByRole("textbox")).toBeInTheDocument();
    expect(asked).toHaveLength(0);
  });

  it("is not there without a language model, and goes when the page may not be changed", async () => {
    const { help, become } = fakeHelp({ is: "off" });
    const page = helpedPage(["Teh plan"], help);
    markWords(page, "Teh plan");
    await screen.findByRole("toolbar", { name: "Formatting" });
    expect(screen.queryByRole("button", { name: "Help" })).not.toBeInTheDocument();
    become({ is: "ready" });
    await userEvent.click(await screen.findByRole("button", { name: "Help" }));
    await screen.findByRole("dialog", { name: "Help with the text" });
    act(() => page.editor.setEditable(false));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});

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
    expect(card.getByRole("button", { name: "Try again" })).toHaveFocus();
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

describe("the menu of blocks", () => {
  const type = (page: OpenPage, words: string) => {
    caretAt(page, [0, page.editor.state.doc.child(0).content.size]);
    typeText(page, words);
  };

  it("goes on writing where the caret is", async () => {
    const { help, asked, say } = fakeHelp();
    const page = helpedPage(["We left at noon "], help);
    type(page, "/conti");
    await userEvent.click(await screen.findByRole("option", { name: /Continue writing/ }));
    const card = within(await screen.findByRole("dialog", { name: "Help with the text" }));
    await waitFor(() => expect(asked).toHaveLength(1));
    expect(asked[0]?.wish).toEqual({ task: "continue" });
    expect(asked[0]?.text).toEqual({ before: [paragraph("We left at noon ", "b0")] });
    say({ is: "whole", blocks: [paragraph("and came home.")] });
    await userEvent.click(card.getByRole("button", { name: "Insert" }));
    expect(lines(page)).toEqual(["We left at noon and came home."]);
  });

  it("has something else to ask for after going on", async () => {
    const { help, asked, say } = fakeHelp();
    const page = helpedPage(["We left at noon "], help);
    type(page, "/conti");
    await userEvent.click(await screen.findByRole("option", { name: /Continue writing/ }));
    const card = within(await screen.findByRole("dialog", { name: "Help with the text" }));
    await waitFor(() => expect(asked).toHaveLength(1));
    say({ is: "whole", blocks: [paragraph("and came home.")] });
    await userEvent.click(card.getByRole("button", { name: "Ask for something else" }));
    const field = card.getByRole("textbox", { name: "What should be written here?" });
    await userEvent.type(field, "A poem{Enter}");
    expect(asked[1]?.wish).toEqual({ task: "own", instruction: "A poem" });
  });

  it("offers it as soon as it is known that there is help, whatever is typed already", async () => {
    const { help, become } = fakeHelp({ is: "off" });
    const page = helpedPage([""], help);
    type(page, "/conti");
    await screen.findByText("Nothing found");
    become({ is: "ready" });
    expect(await screen.findByRole("option", { name: /Continue writing/ })).toBeInTheDocument();
  });

  it("offers nothing of it without a language model", async () => {
    const { help } = fakeHelp({ is: "off" });
    const page = helpedPage([""], help);
    type(page, "/");
    await screen.findByRole("option", { name: /Heading 1/ });
    expect(screen.queryByRole("option", { name: /Continue writing/ })).not.toBeInTheDocument();
  });
});

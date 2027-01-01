import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";

import { select } from "./fuzz/client";
import { madeId } from "./schema/ids";
import {
  addressOf,
  type OpenApp,
  openApp,
  type Opening,
  pageText,
  plan,
  settle,
  shownEditor,
  typeAt,
} from "./testing/app";

const M = madeId("m-1");
const there = `${addressOf(plan)}#mention=${M}`;
const scrolled = vi.fn<(this: Element) => void>();

beforeEach(() => {
  scrolled.mockClear();
  vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    scrolled.call(this);
  });
});
afterEach(() => void vi.restoreAllMocks());

/** Puts the mention at the end of the first line. */
async function putMention(app: OpenApp): Promise<void> {
  const editor = await shownEditor();
  act(() => {
    const { state, view } = editor;
    const mention = state.schema.nodes["mention"]?.create({ id: M, userId: testId("UserId", 2) });
    if (mention === undefined) throw new Error("no mentions");
    view.dispatch(state.tr.insert(state.doc.child(0).nodeSize - 1, mention));
    select({ editor }, 0, 0);
  });
  await settle(app);
}

/** The page with "first@…", where the name is a mention, and the caret at the beginning. */
async function withMention(opening: Opening = {}): Promise<OpenApp> {
  const app = await openApp(opening);
  await pageText();
  await putMention(app);
  return app;
}

const follow = (app: OpenApp) => act(() => app.router.navigate({ href: there }));
const led = () => document.querySelector(".mention[data-led]");

/** What the first line has, with the mention as "@". */
async function firstLine(): Promise<string> {
  const { state } = await shownEditor();
  return state.doc.child(0).textBetween(0, state.doc.child(0).content.size, "", "@");
}

const onTouchScreen = () => {
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((query) => {
    const answer = real(query);
    if (query === "(pointer: coarse)") Object.defineProperty(answer, "matches", { value: true });
    return answer;
  });
};

const GONE = "This mention is no longer in the text.";

describe("a link to a mention", () => {
  it("brings it into view and marks it, with the caret behind it: what is typed takes nothing away", async () => {
    const app = await withMention();
    await follow(app);
    await waitFor(() => expect(led()).not.toBeNull());
    expect(scrolled).toHaveBeenCalledOnce();
    expect(scrolled.mock.contexts[0]).toHaveClass("mention");
    expect(await pageText()).toHaveFocus();
    const editor = await shownEditor();
    expect(editor.state.selection.empty).toBe(true);
    act(() => editor.view.dispatch(editor.state.tr.insertText("!")));
    expect(await firstLine()).toBe("first@!");
    // Drawing it has written nothing, and the first key takes it away.
    fireEvent.keyDown(await pageText(), { key: "a" });
    expect(led()).toBeNull();
  });

  it("does so once, and leaves the person alone afterwards", async () => {
    const app = await withMention();
    await follow(app);
    await waitFor(() => expect(scrolled).toHaveBeenCalledOnce());
    await typeAt(1, 0, "x");
    await settle(app);
    expect(scrolled).toHaveBeenCalledOnce();
  });

  it("opens no keyboard on a touch screen, and says in words where the person is", async () => {
    onTouchScreen();
    const app = await withMention();
    await follow(app);
    expect(await screen.findByText(/^You are mentioned here: first@/)).toHaveRole("status");
    expect(led()).not.toBeNull();
    expect(await pageText()).not.toHaveFocus();
  });

  it("says it to somebody who may only read, and gives them no caret later", async () => {
    const readable = { ...plan, level: "view" } as const;
    const app = await withMention({ at: readable, level: "view" });
    await follow(app);
    expect(await screen.findByText(/^You are mentioned here: first@/)).toHaveRole("status");
    expect(await pageText()).not.toHaveFocus();
  });

  describe("that is not in the text", () => {
    beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
    afterEach(() => vi.useRealTimers());

    it("finds one that arrives a moment later", async () => {
      const app = await openApp();
      await pageText();
      await follow(app);
      expect(scrolled).not.toHaveBeenCalled();
      await putMention(app);
      expect(scrolled).toHaveBeenCalledOnce();
      act(() => void vi.advanceTimersByTime(10_000));
      expect(screen.queryByText(GONE)).not.toBeInTheDocument();
    });

    it("says so after some seconds, and never jumps after that", async () => {
      const app = await openApp();
      await pageText();
      await follow(app);
      expect(screen.queryByText(GONE)).not.toBeInTheDocument();
      act(() => void vi.advanceTimersByTime(5_000));
      expect(await screen.findByText(GONE)).toBeInTheDocument();
      await putMention(app);
      expect(scrolled).not.toHaveBeenCalled();
      expect(led()).toBeNull();
    });
  });
});

import { act, waitFor } from "@testing-library/react";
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

/** The page with "first Ben", where the name is a mention, and the caret at the beginning. */
async function withMention(opening: Opening = {}): Promise<OpenApp> {
  const app = await openApp(opening);
  await pageText();
  const editor = await shownEditor();
  act(() => {
    const { state, view } = editor;
    const mention = state.schema.nodes["mention"]?.create({ id: M, userId: testId("UserId", 2) });
    if (mention === undefined) throw new Error("no mentions");
    view.dispatch(state.tr.insert(state.doc.child(0).nodeSize - 1, mention));
    select({ editor }, 0, 0);
  });
  await settle(app);
  return app;
}

const selected = async () => {
  const { state } = await shownEditor();
  const node: unknown = state.doc.nodeAt(state.selection.from)?.attrs["id"];
  return state.selection.to - state.selection.from === 1 ? node : null;
};

describe("a link to a mention", () => {
  it("brings it into view, marks it and puts the caret there", async () => {
    const { router } = await withMention();
    await act(() => router.navigate({ href: there }));
    await waitFor(async () => expect(await selected()).toBe(M));
    expect(scrolled).toHaveBeenCalledOnce();
    expect(scrolled.mock.contexts[0]).toHaveClass("mention");
    expect(await pageText()).toHaveFocus();
  });

  it("does so once, and leaves the person alone afterwards", async () => {
    const app = await withMention();
    await act(() => app.router.navigate({ href: there }));
    await waitFor(() => expect(scrolled).toHaveBeenCalledOnce());
    const editor = await shownEditor();
    act(() => {
      select({ editor }, 0, 0);
      editor.view.dispatch(editor.state.tr.insertText("x"));
    });
    await settle(app);
    expect(scrolled).toHaveBeenCalledOnce();
    expect(await selected()).toBeNull();
  });

  it("marks it for somebody who may only read, and takes no keyboard", async () => {
    const app = await withMention();
    await act(() => app.router.navigate({ href: addressOf(plan) }));
    const editor = await shownEditor();
    act(() => {
      editor.setEditable(false);
      editor.view.dom.blur();
    });
    await act(() => app.router.navigate({ href: there }));
    await waitFor(() => expect(scrolled).toHaveBeenCalledOnce());
    expect(String(document.getSelection())).toContain("@");
    expect(await pageText()).not.toHaveFocus();
  });

  it("opens the page and nothing more if the text does not have it any more", async () => {
    const app = await openApp();
    await pageText();
    await act(() => app.router.navigate({ href: there }));
    await settle(app);
    expect(scrolled).not.toHaveBeenCalled();
    expect(await pageText()).toHaveTextContent("first");
  });
});

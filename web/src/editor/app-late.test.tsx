import type { Editor } from "@tiptap/core";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { select } from "./fuzz/client";
import { HOLD_MS } from "./session/late";
import { openApp, type OpenApp, pageText, saveState, settle, shownEditor } from "./testing/app";

/**
 * A key as it is pressed in the text: the event, and then what the browser does with a letter, which
 * jsdom leaves out. Enter and Backspace are the editor's own, from the event.
 */
function press(editor: Editor, key: string): void {
  act(() => {
    fireEvent.keyDown(editor.view.dom, { key });
    if (key.length === 1) editor.view.dispatch(editor.state.tr.insertText(key));
  });
}

const linesOf = (editor: Editor): string[] => {
  const lines: string[] = [];
  editor.state.doc.forEach((node) => lines.push(node.textContent));
  return lines;
};

/** Ana has the caret in "sec|ond" when the page starts over, and the server takes its time. */
async function startedOver(): Promise<{ app: OpenApp; first: Editor }> {
  const app = await openApp();
  await pageText();
  await settle(app);
  const first = await shownEditor();
  act(() => {
    select({ editor: first }, 1, 3);
    first.view.focus();
  });
  app.server.isAnswering = false;
  app.server.startOver();
  await settle(app);
  return { app, first };
}

async function answered(app: OpenApp, first: Editor): Promise<Editor> {
  act(() => app.server.answer());
  await settle(app);
  await waitFor(async () => expect(await shownEditor()).not.toBe(first));
  return shownEditor();
}

const asksBeforeLeaving = (): boolean => {
  const leaving = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leaving);
  return leaving.defaultPrevented;
};

const offered = () => screen.queryByRole("region", { name: "These edits were not saved" });

describe("a document that takes the place of another while somebody types", () => {
  it("has the caret where it was, the focus, and what was typed into the old one meanwhile", async () => {
    const { app, first } = await startedOver();
    // The text keeps the focus, and takes what is typed where the person sees it.
    expect(first.view.dom).toHaveAttribute("contenteditable", "true");
    expect(document.activeElement).toBe(first.view.dom);
    for (const key of ["x", "y", "Shift", "Enter", "z"]) press(first, key);
    expect(linesOf(first)).toEqual(["first", "secxy", "zond"]);
    // It is in no document that sends yet: the browser asks before the tab goes.
    expect(asksBeforeLeaving()).toBe(true);

    const next = await answered(app, first);
    expect(linesOf(next)).toEqual(["first", "secxy", "zond"]);
    expect(document.activeElement).toBe(next.view.dom);
    expect(next.state.selection.$head.parentOffset).toBe(1);
    await waitFor(() => expect(saveState()).toBe("Saved"));
    expect(app.server.text()).toEqual(["first", "secxy", "zond"]);
    expect(offered()).not.toBeInTheDocument();
    expect(asksBeforeLeaving()).toBe(false);
  });

  it("takes no key that is pressed anywhere else, and prevents none", async () => {
    const { app, first } = await startedOver();
    press(first, "x");
    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    // As a password in a dialog, a word in the search box, and a key of the browser.
    const went = ["s", "e", "c", "r", "e", "t", "Enter", "F5"].map((key) =>
      fireEvent.keyDown(field, { key }),
    );
    expect(went).not.toContain(false);
    expect(fireEvent.keyDown(first.view.dom, { key: "r", ctrlKey: true })).toBe(true);
    const next = await answered(app, first);
    // What was typed in the text is the page's, and nothing else.
    expect(linesOf(next)).toEqual(["first", "secxond"]);
    // The person went elsewhere: the focus does not come back by itself.
    expect(document.activeElement).toBe(field);
    field.remove();
    await waitFor(() => expect(saveState()).toBe("Saved"));
    expect(app.server.text()).toEqual(["first", "secxond"]);
  });

  it("takes typing for a second and no longer, and then shows what was typed for copying", async () => {
    const { first } = await startedOver();
    press(first, "x");
    await waitFor(() => expect(first.view.dom).toHaveAttribute("contenteditable", "false"), {
      timeout: HOLD_MS + 1000,
    });
    const panel = await screen.findByRole("region", { name: "These edits were not saved" });
    expect(within(panel).getByRole("textbox")).toHaveValue("x");
    expect(asksBeforeLeaving()).toBe(true);
  });

  it("gives the focus back after that second, unless the person has gone elsewhere meanwhile", async () => {
    const { app, first } = await startedOver();
    await waitFor(() => expect(first.view.dom).toHaveAttribute("contenteditable", "false"), {
      timeout: HOLD_MS + 1000,
    });
    const field = document.createElement("input");
    document.body.append(field);
    act(() => field.focus());
    const next = await answered(app, first);
    expect(document.activeElement).toBe(field);
    field.remove();
    expect(linesOf(next)).toEqual(["first", "second"]);
  });

  it("gives the focus and the caret back after that second to somebody who stayed", async () => {
    const { app, first } = await startedOver();
    await waitFor(() => expect(first.view.dom).toHaveAttribute("contenteditable", "false"), {
      timeout: HOLD_MS + 1000,
    });
    // A browser takes the focus from a text that takes no typing. jsdom does not.
    act(() => first.view.dom.blur());
    expect(document.activeElement).toBe(document.body);
    const next = await answered(app, first);
    expect(document.activeElement).toBe(next.view.dom);
    expect(next.state.selection.$head.parentOffset).toBe(3);
  });

  it("types nothing again after a key that moves the caret, and shows the words instead", async () => {
    const { app, first } = await startedOver();
    press(first, "x");
    press(first, "ArrowLeft");
    press(first, "y");
    const next = await answered(app, first);
    expect(linesOf(next)).toEqual(["first", "second"]);
    const panel = await screen.findByRole("region", { name: "These edits were not saved" });
    expect(within(panel).getByRole("textbox")).toHaveValue("xy");
  });

  it("leaves the focus where it is when the text did not have it", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    const first = await shownEditor();
    app.server.startOver();
    await settle(app);
    await waitFor(async () => expect(await shownEditor()).not.toBe(first));
    expect(document.activeElement).not.toBe((await shownEditor()).view.dom);
  });
});

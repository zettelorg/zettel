import type { Editor } from "@tiptap/core";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { select } from "./fuzz/client";
import { HOLD_MS } from "./session/late";
import { ben } from "./session/testing/fake-server";
import { openView } from "./session/testing/view";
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
  it("keeps the focus in the text, shows what was typed, and puts it on offer: nothing is typed again", async () => {
    const { app, first } = await startedOver();
    // The text keeps the focus, and takes what is typed where the person sees it.
    expect(first.view.dom).toHaveAttribute("contenteditable", "true");
    expect(document.activeElement).toBe(first.view.dom);
    for (const key of ["x", "y"]) press(first, key);
    expect(linesOf(first)).toEqual(["first", "secxyond"]);
    // It is in no document that sends: the browser asks before the tab goes.
    expect(asksBeforeLeaving()).toBe(true);

    const next = await answered(app, first);
    // The next document is as the server has it. What was typed is for the person to put in.
    expect(linesOf(next)).toEqual(["first", "second"]);
    const panel = await screen.findByRole("region", { name: "These edits were not saved" });
    expect(within(panel).getByRole("textbox")).toHaveValue("secxyond");
    await waitFor(() => expect(saveState()).toBe("Saved"));
    expect(app.server.text()).toEqual(["first", "second"]);
    expect(asksBeforeLeaving()).toBe(true);
    // The caret is in the block it was in, by the block's name. The block reads otherwise now, so
    // it is at its end: a Backspace takes letters of this line, and not of the one above.
    expect(document.activeElement).toBe(next.view.dom);
    const { $head } = next.state.selection;
    expect([$head.index(0), $head.parentOffset]).toEqual([1, "second".length]);
  });

  it("leaves the focus nowhere when the block of the caret is not in the next document", async () => {
    const { app, first } = await startedOver();
    // A new line, which only the document that was given up has.
    for (const key of ["x", "Enter", "z"]) press(first, key);
    expect(linesOf(first)).toEqual(["first", "secx", "zond"]);
    const next = await answered(app, first);
    expect(linesOf(next)).toEqual(["first", "second"]);
    expect(document.activeElement).not.toBe(next.view.dom);
    const panel = await screen.findByRole("region", { name: "These edits were not saved" });
    expect(within(panel).getByRole("textbox")).toHaveValue("secx\nzond");
  });

  it("takes no key that is pressed anywhere else, and prevents none", async () => {
    const { app, first } = await startedOver();
    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    // As a password in a dialog, a word in the search box, and a key of the browser.
    const went = ["s", "e", "c", "r", "e", "t", "Enter", "F5"].map((key) =>
      fireEvent.keyDown(field, { key }),
    );
    expect(went).not.toContain(false);
    expect(fireEvent.keyDown(first.view.dom, { key: "r", ctrlKey: true })).toBe(true);
    expect(fireEvent.keyDown(first.view.dom, { key: "F5" })).toBe(true);
    const next = await answered(app, first);
    expect(linesOf(next)).toEqual(["first", "second"]);
    // The person went elsewhere: the focus does not come back by itself.
    expect(document.activeElement).toBe(field);
    field.remove();
    expect(offered()).not.toBeInTheDocument();
    expect(app.server.text()).toEqual(["first", "second"]);
  });

  it("takes typing for a second and no longer, and then shows what was typed for copying", async () => {
    const { first } = await startedOver();
    press(first, "x");
    await waitFor(() => expect(first.view.dom).toHaveAttribute("contenteditable", "false"), {
      timeout: HOLD_MS + 1000,
    });
    const panel = await screen.findByRole("region", { name: "These edits were not saved" });
    expect(within(panel).getByRole("textbox")).toHaveValue("secxond");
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

  it("gives the focus back after that second to somebody who stayed, where the caret was", async () => {
    const { app, first } = await startedOver();
    await waitFor(() => expect(first.view.dom).toHaveAttribute("contenteditable", "false"), {
      timeout: HOLD_MS + 1000,
    });
    // A browser takes the focus from a text that takes no typing. jsdom does not.
    act(() => first.view.dom.blur());
    expect(document.activeElement).toBe(document.body);
    const next = await answered(app, first);
    expect(document.activeElement).toBe(next.view.dom);
    // Nothing has changed in the block: the caret is where it was in it.
    const { $head } = next.state.selection;
    expect([$head.index(0), $head.parentOffset]).toEqual([1, 3]);
  });

  it("puts the caret where it was though a line was added above meanwhile: the block is found by its id", async () => {
    const { app, first } = await startedOver();
    const other = openView(app.server, { who: ben });
    app.server.answer();
    await settle(app);
    const next = await shownEditor();
    expect(next).not.toBe(first);
    act(() => {
      other.editor.commands.insertContentAt(0, {
        type: "textBlock",
        attrs: { id: "new", indent: 0, kind: "paragraph" },
      });
    });
    await settle(app);
    expect(linesOf(next)).toEqual(["", "first", "second"]);
    const { $head } = next.state.selection;
    expect([$head.index(0), $head.parentOffset]).toEqual([2, 3]);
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

describe("a text that takes no typing for a while, in the same document", () => {
  it("has its caret where it was when it takes typing again", async () => {
    const app = await openApp();
    await pageText();
    await settle(app);
    const editor = await shownEditor();
    act(() => {
      select({ editor }, 1, 3);
      editor.view.focus();
    });
    act(() => app.server.setLevel("view"));
    await settle(app);
    expect(editor.view.dom).toHaveAttribute("contenteditable", "false");
    act(() => editor.view.dom.blur());
    act(() => app.server.setLevel("edit"));
    await settle(app);
    await waitFor(() => expect(document.activeElement).toBe(editor.view.dom));
    const { $head } = editor.state.selection;
    expect([$head.index(0), $head.parentOffset]).toEqual([1, 3]);
  });
});

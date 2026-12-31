import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Comment, Thread } from "@/api/types";
import type { MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";

import { select } from "./fuzz/client";
import { openApp, pageText, plan, saveState, settle, shownEditor } from "./testing/app";
import { press } from "./ui/testing";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
const THREAD = testId("ThreadId", 1);

const named = { people: [], pages: [] };

/** A server that takes one thread about words, and answers with it from then on. */
function oneThread() {
  const all: Thread[] = [];
  const began = (text: Comment["said"]): Thread => ({
    id: THREAD,
    page_id: plan.id,
    anchor: { kind: "text", quote: "first" },
    status: { state: "open" },
    first: {
      id: testId("CommentId", 1),
      by: {
        kind: "person",
        person: { user_id: testId("UserId", 1), display_name: "Ana" },
        through: null,
      },
      said: text,
      created_at: testTime("2026-12-20T10:00:00Z"),
      edited_at: null,
    },
    replies: 0,
    last: null,
  });
  const handlers: MockHandlers = {
    [`GET ${P}/threads`]: () => ({ open_threads: all.length, items: all, next: null, named }),
    [`GET ${P}/threads/{thread_id}`]: () => {
      const [thread] = all;
      if (thread === undefined) throw new Error("There is no thread");
      return { thread, items: [thread.first], next: null, named };
    },
    [`POST ${P}/threads`]: ({ body }) => {
      const thread = began({ kind: "text", text: body.text ?? [], markdown: "" });
      all.push(thread);
      return thread;
    },
  };
  return handlers;
}

/** Marks the first word of the page, and asks for a comment on it with the key. */
async function commentOnFirst() {
  const editor = await shownEditor();
  act(() => {
    select({ editor }, 0, 0, 5);
    editor.view.focus();
  });
  expect(press({ editor }, "Mod-Alt-m")).toBe(true);
  const field = await screen.findByRole("textbox", { name: "Comment on the marked words" });
  await waitFor(() => expect(field).toHaveFocus());
  return { editor, field };
}

const side = () => screen.findByRole("complementary", { name: "Comments" });

describe("a comment on words of the text", () => {
  it("is written beside the text, sent with the place of its words, and is a thread there then", async () => {
    const app = await openApp({ more: oneThread() });
    await pageText();
    await settle(app);
    await commentOnFirst();
    const panel = within(await side());
    expect(panel.getByRole("region", { name: "New comment" })).toHaveTextContent("on: first");
    await app.user.keyboard("Is it?{Enter}");
    const thread = await panel.findByRole("article", {
      name: "Comment by Ana on: first, no answers, open",
    });
    await waitFor(() => expect(thread).toHaveFocus());
    const [sent] = app.api.calls(`POST ${P}/threads`);
    const place: unknown = expect.stringMatching(/^(?:[0-9a-f]{2})+$/);
    const text = [{ type: "text", text: "Is it?", marks: [] }];
    expect(sent?.body).toEqual({ start: place, end: place, text });
    expect(await screen.findByRole("button", { name: "Comments, 1 open" })).toBeInTheDocument();
  });

  it("waits until the page is saved, because the server has to know the letters", async () => {
    const app = await openApp({ more: oneThread() });
    await pageText();
    await settle(app);
    app.server.autosave = false;
    const editor = await shownEditor();
    act(() => {
      select({ editor }, 0, 0);
      editor.view.dispatch(editor.state.tr.insertText("First "));
    });
    expect(saveState()).toBe("Saving…");
    await commentOnFirst();
    await app.user.keyboard("Is it?{Enter}");
    expect(await screen.findByText(/sent as soon as the page is saved/)).toBeInTheDocument();
    expect(app.api.calls(`POST ${P}/threads`)).toHaveLength(0);
    act(() => app.server.save());
    await settle(app);
    await waitFor(() => expect(app.api.calls(`POST ${P}/threads`)).toHaveLength(1));
  });

  it("goes back to the text when it is closed, and keeps what was typed for the next one", async () => {
    const app = await openApp({ more: oneThread() });
    await pageText();
    await settle(app);
    const { editor } = await commentOnFirst();
    await app.user.keyboard("Is it?{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("complementary", { name: "Comments" })).not.toBeInTheDocument(),
    );
    expect(editor.view.hasFocus()).toBe(true);
    const { from, to } = editor.state.selection;
    expect(editor.state.doc.textBetween(from, to)).toBe("first");
    const { field } = await commentOnFirst();
    expect(field).toHaveTextContent("Is it?");
  });

  it("says so when its words are gone from the text by the time it is sent", async () => {
    const app = await openApp({ more: oneThread() });
    await pageText();
    await settle(app);
    const { editor } = await commentOnFirst();
    act(() => editor.view.dispatch(editor.state.tr.delete(1, 6)));
    await settle(app);
    await app.user.keyboard("Is it?{Enter}");
    expect(await screen.findByText(/no longer in the text/)).toBeInTheDocument();
    expect(app.api.calls(`POST ${P}/threads`)).toHaveLength(0);
  });
});

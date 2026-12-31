import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Comment, Thread } from "@/api/types";
import { commentDraftsOf, keepCommentDraft } from "@/api/comment-drafts";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { drawn } from "@/test/drawn";
import { testId, testTime } from "@/test/ids";

import { select } from "./fuzz/client";
import { openApp, pageText, plan, saveState, settle, shownEditor } from "./testing/app";
import { press } from "./ui/testing";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
const THREAD = testId("ThreadId", 1);

const named = { people: [], pages: [] };

/** A thread on the first word of the page, by Ana. */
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

/** A server that takes one thread about words, and answers with it from then on. */
function oneThread(until: Promise<void> = Promise.resolve()) {
  const all: Thread[] = [];
  const handlers: MockHandlers = {
    [`GET ${P}/threads`]: () => ({ open_threads: all.length, items: all, next: null, named }),
    [`GET ${P}/threads/{thread_id}`]: () => {
      const [thread] = all;
      if (thread === undefined) throw new Error("There is no thread");
      return { thread, items: [thread.first], next: null, named };
    },
    [`POST ${P}/threads`]: async ({ body }) => {
      await until;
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

const FIELD = "Comment on the marked words";
const theField = () => screen.findByRole("textbox", { name: FIELD });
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
    // It is shown as it will go: whoever wants to go on writing takes it back into its field.
    expect(screen.queryByRole("textbox", { name: FIELD })).not.toBeInTheDocument();
    await app.user.click(screen.getByRole("button", { name: "Change it" }));
    await waitFor(async () => expect(await theField()).toHaveFocus());
    await app.user.keyboard(" Or not?");
    act(() => app.server.save());
    await settle(app);
    expect(app.api.calls(`POST ${P}/threads`)).toHaveLength(0);
    expect(await theField()).toHaveTextContent("Is it? Or not?");
    await app.user.keyboard("{Enter}");
    await waitFor(() => expect(app.api.calls(`POST ${P}/threads`)).toHaveLength(1));
    expect(app.api.calls(`POST ${P}/threads`)[0]?.body).toMatchObject({
      text: [{ text: "Is it? Or not?" }],
    });
  });

  it("goes by itself once the page is saved, and drops nothing that was typed for it since", async () => {
    const app = await openApp({ more: oneThread() });
    await pageText();
    await settle(app);
    app.server.autosave = false;
    const editor = await shownEditor();
    act(() => {
      select({ editor }, 0, 0);
      editor.view.dispatch(editor.state.tr.insertText("First "));
    });
    await commentOnFirst();
    await app.user.keyboard("Is it?{Enter}");
    await screen.findByText(/sent as soon as the page is saved/);
    // The same comment is open in another tab, where somebody goes on with it.
    const [draft] = commentDraftsOf(plan.id);
    if (draft === undefined) throw new Error("Nothing is kept");
    keepCommentDraft({ ...draft, text: "Is it? Or not?" }, { type: "doc", more: true });
    act(() => app.server.save());
    await settle(app);
    await waitFor(() => expect(app.api.calls(`POST ${P}/threads`)).toHaveLength(1));
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(commentDraftsOf(plan.id).map(({ text }) => text)).toEqual(["Is it? Or not?"]);
  });

  it("does not come back to a panel that was closed, nor to a comment that was begun since", async () => {
    const answer = deferred();
    const app = await openApp({ more: oneThread(answer.promise) });
    await pageText();
    await settle(app);
    const { editor } = await commentOnFirst();
    await app.user.keyboard("Is it?{Enter}");
    await screen.findByText(/Sending…/);
    await app.user.click(screen.getByRole("button", { name: "Close the comments" }));
    // It is on its way: nobody says that it was not sent, or it would be sent twice.
    expect(screen.queryByText(/which was not sent/)).not.toBeInTheDocument();
    act(() => editor.view.focus());
    // Another one is begun, with a field of its own and nothing of the first in it.
    const { field } = await commentOnFirst();
    expect(field).toHaveTextContent(/^$/);
    await app.user.keyboard("And this");
    answer.resolve();
    expect(await screen.findByText("Comment sent")).toBeInTheDocument();
    expect(await theField()).toHaveTextContent("And this");
    expect(await theField()).toHaveFocus();
    expect(commentDraftsOf(plan.id).map(({ text }) => text)).toEqual(["And this"]);
  });

  it("leaves the keyboard to whoever has gone on in the text, with the panel closed or open", async () => {
    const answer = deferred();
    const app = await openApp({ more: oneThread(answer.promise) });
    await pageText();
    await settle(app);
    const { editor } = await commentOnFirst();
    await app.user.keyboard("Is it?{Enter}");
    await screen.findByText(/Sending…/);
    act(() => editor.view.focus());
    answer.resolve();
    expect(await within(await side()).findByRole("article")).toBeInTheDocument();
    expect(editor.view.hasFocus()).toBe(true);
    await app.user.click(screen.getByRole("button", { name: "Close the comments" }));
    expect(screen.queryByRole("complementary", { name: "Comments" })).not.toBeInTheDocument();
  });

  it("says why one was refused with that one, also when its words are to be said of others", async () => {
    const app = await openApp({
      more: { ...oneThread(), [`POST ${P}/threads`]: () => apiFailure("conflict") },
    });
    await pageText();
    await settle(app);
    await commentOnFirst();
    await app.user.keyboard("Is it?{Enter}");
    expect(
      await screen.findByText(/^Your comment was not sent\. These words are/),
    ).toBeInTheDocument();
    await app.user.keyboard("{Escape}");
    await commentOnFirst();
    expect(await theField()).toHaveTextContent("Is it?");
    const alert = within(await side()).getByRole("alert");
    expect(alert).toHaveTextContent(/^When you sent this before: Your comment was not sent\./);
    // Whoever gives these words up begins with nothing of them, nor of what became of them.
    await app.user.keyboard("{Control>}a{/Control}{Backspace}{Escape}");
    const { field } = await commentOnFirst();
    expect(field).toHaveTextContent(/^$/);
    expect(within(await side()).queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says what became of one that was left on its way, with it, though another was begun since", async () => {
    const answer = deferred();
    const app = await openApp({
      more: {
        ...oneThread(),
        [`POST ${P}/threads`]: async () => {
          await answer.promise;
          return apiFailure("internal");
        },
      },
    });
    await pageText();
    await settle(app);
    const { editor } = await commentOnFirst();
    await app.user.keyboard("Is it?{Enter}");
    await screen.findByText(/Sending…/);
    act(() => editor.view.focus());
    await commentOnFirst();
    await app.user.keyboard("And this");
    answer.resolve();
    const said = await screen.findByText(/^You wrote the comment/);
    expect(said).toHaveTextContent(
      /“Is it\?” on words that you had marked\. We don't know if your comment was sent\./,
    );
    expect(said).not.toHaveTextContent("was not sent");
    expect(within(await side()).queryByRole("alert")).not.toBeInTheDocument();
    expect(await theField()).toHaveFocus();
  });

  it.each(["is refused", "has lost its words"])(
    "leaves the keyboard in the text when it %s late",
    async (what) => {
      const answer = deferred();
      const app = await openApp({
        more: {
          ...oneThread(),
          [`POST ${P}/threads`]: async () => {
            await answer.promise;
            return apiFailure("conflict");
          },
        },
      });
      await pageText();
      await settle(app);
      const isLost = what === "has lost its words";
      app.server.autosave = !isLost;
      const editor = await shownEditor();
      if (isLost) act(() => editor.view.dispatch(editor.state.tr.insertText("!", 6)));
      await commentOnFirst();
      await app.user.keyboard("Is it?{Enter}");
      await screen.findByText(isLost ? /as soon as the page is saved/ : /Sending…/);
      act(() => {
        editor.view.focus();
        if (isLost) editor.view.dispatch(editor.state.tr.delete(1, 6));
      });
      act(() => app.server.save());
      answer.resolve();
      expect(await within(await side()).findByRole("alert")).toBeInTheDocument();
      expect(await theField()).toHaveTextContent("Is it?");
      await drawn();
      expect(editor.view.hasFocus()).toBe(true);
    },
  );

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

it("gives the words of a resolved thread the focus when somebody goes to them who may only read", async () => {
  const resolved: Thread = {
    ...began({ kind: "text", text: [{ type: "text", text: "Is it?", marks: [] }], markdown: "" }),
    status: { state: "resolved", by: null, at: testTime("2026-12-20T10:00:00Z") },
  };
  const app = await openApp({
    at: { ...plan, level: "view" },
    level: "view",
    more: {
      [`GET ${P}/threads`]: ({ query }) => {
        const items = query["state"] === "resolved" ? [resolved] : [];
        return { open_threads: 0, items, next: null, named };
      },
      [`GET ${P}/threads/{thread_id}`]: () => ({
        thread: resolved,
        items: [resolved.first],
        next: null,
        named,
      }),
    },
  });
  // Whoever only reads has no text box, and an editor all the same.
  const editor = await shownEditor();
  const type = editor.schema.marks["comment"];
  if (type === undefined) throw new Error("There is no mark for comments");
  act(() => editor.view.dispatch(editor.state.tr.addMark(1, 6, type.create({ threadId: THREAD }))));
  await app.user.click(await screen.findByRole("button", { name: "Comments" }));
  await app.user.click(await screen.findByRole("tab", { name: "Resolved" }));
  expect(document.querySelector(`[data-of="${THREAD}"]`)).toBeNull();
  await app.user.click(await screen.findByTitle("Show in the text"));
  await drawn();
  const words = document.querySelector(`[data-of="${THREAD}"]`);
  expect(words).toHaveTextContent("first");
  expect(words).toHaveFocus();
});

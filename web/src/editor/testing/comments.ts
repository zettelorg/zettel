import { act, screen, waitFor } from "@testing-library/react";
import { expect } from "vitest";

import type { Comment, Thread } from "@/api/types";
import type { MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";

import { focusText } from "../focusText";
import { select } from "../fuzz/client";
import { press } from "../ui/testing";
import { plan, shownEditor } from "./app";

export const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
export const THREAD = testId("ThreadId", 1);

export const named = { people: [], pages: [] };

/** A thread on the first word of the page, by Ana. */
export const began = (text: Comment["said"]): Thread => ({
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
export function oneThread(until: Promise<void> = Promise.resolve()) {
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
export async function commentOnFirst() {
  const editor = await shownEditor();
  act(() => {
    select({ editor }, 0, 0, 5);
    focusText(editor);
  });
  expect(press({ editor }, "Mod-Alt-m")).toBe(true);
  const field = await screen.findByRole("textbox", { name: "Comment on the marked words" });
  await waitFor(() => expect(field).toHaveFocus());
  return { editor, field };
}

export const FIELD = "Comment on the marked words";
export const theField = () => screen.findByRole("textbox", { name: FIELD });
export const side = () => screen.findByRole("complementary", { name: "Comments" });

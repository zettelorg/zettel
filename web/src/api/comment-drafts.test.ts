import { expect, it } from "vitest";

import { testId } from "../test/ids";
import {
  commentDraftsOf,
  dropCommentDraft,
  hasCommentDraft,
  keepCommentDraft,
  keptCommentWords,
} from "./comment-drafts";

const page = testId("PageId", 1);
const thread = testId("ThreadId", 2);

it("keeps the words of a place, and tells of them by their page", () => {
  const draft = { place: "thread:2", page, thread, text: "Yes" };
  keepCommentDraft(draft, { type: "doc" });
  keepCommentDraft({ place: "page:9", page: testId("PageId", 9), thread: null, text: "No" }, {});
  expect(keptCommentWords("thread:2")).toEqual({ type: "doc" });
  expect(commentDraftsOf(page)).toEqual([draft]);
  dropCommentDraft("thread:2");
  expect(commentDraftsOf(page)).toEqual([]);
  expect(hasCommentDraft("page:9")).toBe(true);
});

/**
 * Whoever drops a draft, each with the word of its writer that it has for that: they emptied the
 * field, the server has the comment, or they put it away. A new one here is a decision.
 */
const DROPS: Readonly<Record<string, string>> = {
  "editor/comment/field.ts": "the field was emptied",
  "features/comments/desk.tsx": "the server has it",
  "features/comments/kept.tsx": "it was put away",
};

it("is dropped by nobody without the word of whoever typed it", () => {
  const sources = import.meta.glob<string>("../**/*.{ts,tsx}", {
    query: "?raw",
    import: "default",
    eager: true,
  });
  const users = Object.entries(sources)
    .filter(([path]) => !/\.test\.|\/api\/|comment-drafts/.test(path))
    .filter(([, text]) => /\b(?:dropCommentDraft|keepCommentDraft)\(/.test(text))
    .map(([path]) => path.replace("../", ""));
  expect(users.sort()).toEqual(Object.keys(DROPS).sort());
});

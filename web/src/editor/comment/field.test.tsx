import { Editor } from "@tiptap/core";
import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { limits } from "@/api/limits";
import type { Inline } from "@/api/types";
import { commentDraftsOf, dropCommentDraft, hasCommentDraft } from "@/api/comment-drafts";
import { runErasers } from "@/lib/erasers";
import { writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";

import type { PageDirectory, PageEntry } from "../ui/pages/directory";
import { press, typeText } from "../ui/testing";
import { CommentField, type CommentFieldProps } from "./CommentField";

const LABEL = "Add a comment…";
const PLACE = "page:plan";
const PLAN = testId("PageId", 7);

const plain = (text: string): Inline => ({ type: "text", text, marks: [] });

function open(props: Partial<CommentFieldProps> = {}) {
  const onSend = vi.fn<(said: Inline[]) => void>();
  const onClose = vi.fn<() => void>();
  const view = render(
    <CommentField
      place={PLACE}
      page={PLAN}
      thread={null}
      label={LABEL}
      action="Comment"
      pages={null}
      people={() => null}
      opening="asked"
      problem={null}
      onSend={onSend}
      onClose={onClose}
      {...props}
    />,
  );
  const text = screen.getByRole("textbox", { name: LABEL });
  const editor: unknown = "editor" in text ? text.editor : null;
  if (!(editor instanceof Editor)) throw new Error("The field has no editor");
  return { editor, text, onSend, onClose, view };
}

/** What Enter would send now. */
function sent(field: ReturnType<typeof open>): Inline[] | undefined {
  field.onSend.mockClear();
  press(field, "Enter");
  return field.onSend.mock.calls[0]?.[0];
}

const sendButton = () => screen.getByRole("button", { name: "Comment" });

describe("the keys of the field", () => {
  it("sends with Enter, as one line with the marks that were typed", () => {
    const field = open();
    typeText(field, "Is that the ");
    press(field, "Mod-b");
    typeText(field, "14th");
    press(field, "Mod-b");
    typeText(field, "?");
    expect(sent(field)).toEqual([
      plain("Is that the "),
      { type: "text", text: "14th", marks: [{ type: "bold" }] },
      plain("?"),
    ]);
  });

  it("ends a line with Shift and Enter, and sends nothing then", () => {
    const field = open();
    typeText(field, "one");
    press(field, "Shift-Enter");
    typeText(field, "two");
    expect(field.onSend).not.toHaveBeenCalled();
    expect(sent(field)).toEqual([plain("one"), { type: "line_break" }, plain("two")]);
  });

  it("sends nothing while nothing is said, and the button says so", () => {
    const field = open();
    expect(sendButton()).toBeDisabled();
    typeText(field, "  ");
    press(field, "Shift-Enter");
    expect(sent(field)).toBeUndefined();
    expect(sendButton()).toBeDisabled();
    typeText(field, "a");
    expect(sendButton()).toBeEnabled();
  });

  it("closes with Escape and keeps the words for its place", () => {
    const field = open();
    typeText(field, "Not yet");
    press(field, "Escape");
    expect(field.onClose).toHaveBeenCalledTimes(1);
    field.view.unmount();
    expect(hasCommentDraft(PLACE)).toBe(true);
    // Opened again, at this place and at no other, the words are there.
    const elsewhere = open({ place: "thread:other" });
    expect(sent(elsewhere)).toBeUndefined();
    elsewhere.view.unmount();
    expect(sent(open())).toEqual([plain("Not yet")]);
  });

  it("takes back a word with Ctrl Z, and brings it again with Shift", () => {
    const field = open();
    typeText(field, "one two");
    press(field, "Mod-z");
    expect(field.text).toHaveTextContent(/^one$/);
    press(field, "Mod-z");
    expect(field.text).toHaveTextContent(/^$/);
    press(field, "Mod-Shift-z");
    press(field, "Mod-y");
    expect(field.text).toHaveTextContent(/^one two$/);
  });
});

describe("what is kept of a comment", () => {
  it("is forgotten when the field is emptied, and when its owner says that it was sent", () => {
    const field = open();
    typeText(field, "a");
    expect(hasCommentDraft(PLACE)).toBe(true);
    press(field, "Backspace");
    act(() => {
      field.editor.commands.clearContent(true);
    });
    expect(hasCommentDraft(PLACE)).toBe(false);
    typeText(field, "b");
    dropCommentDraft(PLACE, field.editor.getJSON());
    expect(hasCommentDraft(PLACE)).toBe(false);
  });

  it("is there again in a browser that keeps nothing, until the person signs out", async () => {
    const keepsNothing = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });
    const field = open();
    typeText(field, "Not yet");
    field.view.unmount();
    expect(hasCommentDraft(PLACE)).toBe(true);
    const again = open();
    expect(again.text).toHaveTextContent("Not yet");
    again.view.unmount();
    await runErasers();
    expect(hasCommentDraft(PLACE)).toBe(false);
    keepsNothing.mockRestore();
  });

  it("is not read when the editor did not write it: the field begins with the comment instead", () => {
    writeStored(
      `comment-draft:${PLACE}`,
      JSON.stringify({ type: "doc", content: [{ type: "table" }] }),
    );
    expect(sent(open({ initial: [plain("As it was")] }))).toEqual([plain("As it was")]);
  });

  it("begins with the comment that is changed, without what no comment may have", () => {
    const field = open({
      initial: [
        { type: "text", text: "red", marks: [{ type: "color", text: "rose", background: null }] },
        { type: "line_break" },
        { type: "mention", id: null, user_id: testId("UserId", 2) },
      ],
      people: (id) => (id === testId("UserId", 2) ? "Ben" : null),
    });
    expect(field.text).toHaveTextContent("red@Ben");
    expect(field.text.querySelector("bdi")).toHaveTextContent("Ben");
    expect(sent(field)).toEqual([
      plain("red"),
      { type: "line_break" },
      { type: "mention", id: null, user_id: testId("UserId", 2) },
    ]);
  });
});

describe("what is kept of a comment whose place is gone", () => {
  it("is what it says as plain text, with the page and the thread it was written at", () => {
    const thread = testId("ThreadId", 4);
    const field = open({
      place: "thread:four",
      thread,
      initial: [
        plain("Ask "),
        { type: "mention", id: null, user_id: testId("UserId", 2) },
        { type: "line_break" },
      ],
      people: () => "Ben",
    });
    typeText(field, "soon");
    field.view.unmount();
    expect(commentDraftsOf(PLAN)).toMatchObject([
      { place: "thread:four", page: PLAN, thread, text: "Ask @Ben\nsoon" },
    ]);
    expect(commentDraftsOf(testId("PageId", 8))).toEqual([]);
  });

  it("still fills the field with what an older version of the app has kept", () => {
    const words = {
      type: "doc",
      content: [{ type: "line", content: [{ type: "text", text: "Old" }] }],
    };
    writeStored(`comment-draft:${PLACE}`, JSON.stringify(words));
    const field = open();
    expect(sent(field)).toEqual([plain("Old")]);
    expect(commentDraftsOf(PLAN)).toEqual([]);
    typeText(field, "er");
    expect(commentDraftsOf(PLAN)).toMatchObject([{ text: "Older" }]);
  });
});

describe("the people in a comment", () => {
  const person = (n: number) => ({ id: testId("UserId", n), name: `Person ${n}`, hint: "" });
  const pages: PageDirectory = {
    find: () => null,
    subscribe: () => () => undefined,
    search: () => [],
    href: () => "",
    open: () => undefined,
    createSubpage: () => Promise.reject(new Error("not here")),
    people: {
      find: (id) => (id === person(2).id ? person(2).name : null),
      subscribe: () => () => undefined,
      search: () => [person(2)],
    },
  };

  it("are offered behind @, and the chosen one is mentioned", async () => {
    const field = open({ pages, people: () => person(2).name });
    typeText(field, "ask @pe");
    expect(await screen.findByRole("option", { name: /Person 2/ })).toBeInTheDocument();
    press(field, "Enter");
    expect(field.text).toHaveTextContent("ask @Person 2");
    expect(sent(field)).toMatchObject([
      { text: "ask " },
      { type: "mention", user_id: person(2).id },
      { text: " " },
    ]);
  });

  it("are no more than the server takes, which the field says", () => {
    const many = Array.from({ length: limits.comment_people + 1 }, (_, n): Inline => ({
      type: "mention",
      id: null,
      user_id: person(n + 1).id,
    }));
    const field = open({ initial: many });
    expect(screen.getByRole("status")).toHaveTextContent("A comment mentions at most 20 people");
    expect(sendButton()).toBeDisabled();
    expect(sent(field)).toBeUndefined();
  });
});

describe("the length of a comment", () => {
  const limit = limits.comment_chars;

  it("is said when little room is left, and one letter too many is not sent", () => {
    const field = open({ initial: [plain("a".repeat(limit - 1))] });
    expect(screen.getByText("1 left")).toBeInTheDocument();
    typeText(field, "b");
    expect(screen.getByText("0 left")).toBeInTheDocument();
    expect(sent(field)).toHaveLength(1);
    typeText(field, "c");
    expect(screen.getByRole("status")).toHaveTextContent(
      /^1 too many: a comment has at most .* characters$/,
    );
    expect(sendButton()).toBeDisabled();
    expect(sent(field)).toBeUndefined();
  });

  it("is not said while there is room", () => {
    const field = open();
    typeText(field, "short");
    expect(screen.queryByText(/ left$/)).not.toBeInTheDocument();
  });
});

describe("links", () => {
  it("makes a link of an address that is typed, with the space or the Enter behind it", () => {
    const field = open();
    typeText(field, "see example.org/a and www.example.org");
    const link = (href: string, text: string): Inline => ({
      type: "text",
      text,
      marks: [{ type: "link", href }],
    });
    expect(sent(field)).toEqual([
      plain("see "),
      link("https://example.org/a", "example.org/a"),
      plain(" and "),
      link("https://www.example.org", "www.example.org"),
    ]);
  });

  it("makes one of the whole address when the caret stands inside it", () => {
    const field = open();
    typeText(field, "example.org/plan");
    act(() => {
      field.editor.commands.setTextSelection(field.editor.state.selection.from - 2);
    });
    const whole: Inline = {
      type: "text",
      text: "example.org/plan",
      marks: [{ type: "link", href: "https://example.org/plan" }],
    };
    expect(sent(field)).toEqual([whole]);
    // What is kept, in case the server refuses it, has the same link.
    expect(sent(field)).toEqual([whole]);
  });

  it("offers the pages of the workspace behind [[, and puts a link to the chosen one", async () => {
    const plan: PageEntry = {
      id: testId("PageId", 7),
      title: "Plan",
      icon: null,
      place: "General",
    };
    const pages: PageDirectory = {
      find: (id) => (id === plan.id ? plan : null),
      subscribe: () => () => undefined,
      search: () => [plan],
      href: () => "/w/family/p/plan",
      open: () => undefined,
      createSubpage: () => Promise.reject(new Error("not here")),
    };
    const field = open({ pages });
    typeText(field, "as in [[pl");
    expect(await screen.findByRole("option", { name: /Plan/ })).toBeInTheDocument();
    // Enter takes the entry of the menu, and sends nothing.
    press(field, "Enter");
    expect(field.onSend).not.toHaveBeenCalled();
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(sent(field)).toEqual([
      plain("as in "),
      { type: "page_link", page_id: plan.id },
      plain(" "),
    ]);
    // Escape closes the menu first, and the field only when none is open.
    typeText(field, "[[");
    await screen.findByRole("listbox");
    press(field, "Escape");
    expect(field.onClose).not.toHaveBeenCalled();
    press(field, "Escape");
    expect(field.onClose).toHaveBeenCalledTimes(1);
  });
});

it("says why what was sent last was not taken", () => {
  open({ problem: "This thread is full. Start a new one." });
  expect(screen.getByRole("alert")).toHaveTextContent("This thread is full. Start a new one.");
});

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { testId } from "@/test/ids";

import { closedToggles } from "../../flat/outlinePlugin";
import { storedPage } from "../../fuzz/seed";
import { fetched } from "../lazy";
import { sharedContents } from "./contentsView";
import type { PageDirectory } from "../pages/directory";
import { NO_HEADINGS } from "./HeadingList";
import { closePagesAfterEach, openStored } from "../testing";

// As a page has it a moment after it has opened.
await fetched(sharedContents);
closePagesAfterEach();

const listed = () => {
  const list = screen.queryByRole("navigation", { name: "Headings of this page" });
  return list === null
    ? []
    : within(list)
        .getAllByRole("button")
        .map(({ textContent }) => textContent);
};

const heading = (level: number, text: string) => ({
  type: "textBlock",
  attrs: { id: `h${text}`, kind: "heading", level },
  content: text === "" ? [] : [{ type: "text", text }],
});

const page = () =>
  openStored(
    storedPage([
      { type: "contents", attrs: { id: "c" } },
      heading(1, "Plan"),
      { type: "textBlock", attrs: { id: "w" }, content: [{ type: "text", text: "Words" }] },
      heading(2, "Costs"),
      heading(2, ""),
    ]),
  );

it("lists the headings that say something, and follows them while somebody writes", () => {
  const { editor } = page();
  expect(listed()).toEqual(["Plan", "Costs"]);
  act(() => {
    editor.view.dispatch(editor.state.tr.insertText(" B", 6));
  });
  expect(listed()).toEqual(["Plan B", "Costs"]);
  act(() => {
    editor.view.dispatch(editor.state.tr.delete(1, editor.state.doc.content.size));
  });
  expect(listed()).toEqual([]);
  expect(screen.getByText(NO_HEADINGS)).toBeInTheDocument();
});

it("has the title of a page that a heading links to, also when that page gets another one", () => {
  const plan = testId("PageId", 1);
  const listeners = new Set<() => void>();
  const entry = { id: plan, title: "Trip", icon: null, place: "" };
  const pages: PageDirectory = {
    find: (id) => (id === plan ? entry : null),
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    search: () => [],
    href: () => "/",
    open: () => undefined,
    createSubpage: () => Promise.resolve(plan),
  };
  const linked = { type: "pageLink", attrs: { pageId: plan } };
  openStored(
    storedPage([
      { type: "contents", attrs: { id: "c" } },
      { ...heading(1, ""), content: [{ type: "text", text: "On " }, linked] },
    ]),
    { ui: [{ pages }] },
  );
  expect(listed()).toEqual(["On Trip"]);
  entry.title = "Journey";
  act(() => listeners.forEach((listener) => listener()));
  expect(listed()).toEqual(["On Journey"]);
});

it("leads to a heading, with the caret at its end and the heading at the top", async () => {
  const { editor } = page();
  const led = vi.spyOn(Element.prototype, "scrollIntoView");
  await userEvent.click(screen.getByRole("button", { name: "Costs" }));
  expect(editor.state.selection.$head.parent.textContent).toBe("Costs");
  expect(editor.view.hasFocus()).toBe(true);
  expect(led.mock.contexts.at(-1)).toBe(editor.view.dom.children[3]);
  expect(led).toHaveBeenLastCalledWith({ block: "start" });
  expect(closedToggles(editor.state).size).toBe(0);
});

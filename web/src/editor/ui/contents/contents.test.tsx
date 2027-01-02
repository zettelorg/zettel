import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { NO_HEADINGS } from "@/ui/shown/contents/HeadingList";

import { closedToggles } from "../../flat/outlinePlugin";
import { closePagesAfterEach, openPage } from "../testing";

closePagesAfterEach();

const listed = () => {
  const list = screen.queryByRole("navigation", { name: "Headings of this page" });
  return list === null
    ? []
    : within(list)
        .getAllByRole("button")
        .map(({ textContent }) => textContent);
};

const page = () =>
  openPage([
    { type: "contents" },
    { type: "textBlock", attrs: { kind: "heading", level: 1 }, content: [{ type: "text", text: "Plan" }] },
    { type: "textBlock", content: [{ type: "text", text: "Words" }] },
    { type: "textBlock", attrs: { kind: "heading", level: 2 }, content: [{ type: "text", text: "Costs" }] },
    { type: "textBlock", attrs: { kind: "heading", level: 2 } },
  ]);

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

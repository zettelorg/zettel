import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { closePagesAfterEach } from "../testing";
import { fakeFiles, fileNumber, type FilesPage, openFiles, pageOf, picture } from "./testing";

closePagesAfterEach();

const attrsOf = ({ editor }: FilesPage, index = 0) => editor.state.doc.child(index).attrs;

/** Counts the changes to the page from now on. */
function changes({ editor }: FilesPage) {
  const seen = { count: 0 };
  editor.on("transaction", ({ transaction }) => {
    if (transaction.docChanged) seen.count += 1;
  });
  return seen;
}

describe("where a picture is on its line", () => {
  const open = (attrs: Record<string, unknown> = {}) =>
    openFiles(pageOf(picture({ fileId: fileNumber(7), ...attrs })), fakeFiles().store);
  const button = (name: string) => screen.getByRole("button", { name });

  it("is chosen with the buttons on it, one change at a time", async () => {
    const page = open();
    const seen = changes(page);
    expect(button("Left")).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(button("Right"));
    expect(attrsOf(page)["align"]).toBe("end");
    expect(button("Right")).toHaveAttribute("aria-pressed", "true");
    expect(button("Left")).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(button("Right"));
    expect(seen.count).toBe(1);
    // Where it is anyway is not written.
    await userEvent.click(button("Left"));
    expect(attrsOf(page)["align"]).toBeNull();
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("is the usual place for one that this version does not know", () => {
    open({ align: "above" });
    expect(button("Left")).toHaveAttribute("aria-pressed", "true");
  });

  it("is said by the block, also before what draws the picture has come", () => {
    const page = open({ align: "center" });
    expect(page.editor.view.dom.querySelector('[data-block="image"]')).toHaveAttribute(
      "data-align",
      "center",
    );
  });

  it("leaves the keyboard on the button, and Escape gives it back to the text", async () => {
    const page = open();
    button("Centre").focus();
    await userEvent.keyboard("{Enter}");
    expect(attrsOf(page)["align"]).toBe("center");
    expect(button("Centre")).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("follows the side that the handle is on", () => {
    for (const [align, x, wide, wider] of [
      [null, 300, 50, "ArrowRight"],
      // One in the middle grows on both sides, so the pointer is half its width away from there.
      ["center", 400, 50, "ArrowRight"],
      ["end", 300, 50, "ArrowLeft"],
    ] as const) {
      const page = open({ width: 80, align });
      const handle = screen.getByRole("slider", { name: "Width" });
      const room = handle.closest(".blk-figure-room");
      if (!room) throw new Error("The picture has no room");
      const box = { left: 100, right: 500, width: 400 };
      Object.assign(room, { getBoundingClientRect: () => box });
      fireEvent.pointerDown(handle, { pointerId: 1, clientX: 420 });
      fireEvent.pointerMove(handle, { pointerId: 1, clientX: x });
      fireEvent.pointerUp(handle, { pointerId: 1 });
      expect(attrsOf(page)["width"]).toBe(wide);
      fireEvent.keyDown(handle, { key: wider });
      expect(attrsOf(page)["width"]).toBe(wide + 5);
      act(() => page.editor.destroy());
    }
  });
});

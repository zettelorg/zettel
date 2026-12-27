import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { caretAt, closePagesAfterEach, openPage, press, shown } from "../testing";
import { CARRIED } from "./held";
import { NO_MENU } from "./shown";
import { carrying, grip, handle, hover, item, slowHandle } from "./testing";

closePagesAfterEach();

/** A page whose handle comes when the test says so. */
function openEarly(lines: readonly string[]) {
  const slow = slowHandle();
  return { slow, page: openPage(lines, { ui: [{ loadHandle: slow.load }] }) };
}

const waiting = () => screen.queryByRole("status");
const type = ({ editor }: ReturnType<typeof openEarly>["page"], text: string) =>
  act(() => editor.view.dispatch(editor.state.tr.insertText(text)));
/** The pointer comes to the text. */
const point = ({ editor }: ReturnType<typeof openEarly>["page"], how = "pointerenter") =>
  act(() => void editor.view.dom.dispatchEvent(new Event(how)));

/** A drop on the text that carries these kinds. Says whether the editor took it for its own. */
function dropOf({ editor }: ReturnType<typeof openEarly>["page"], types: string[]): boolean {
  const drop = new MouseEvent("drop", { bubbles: true, cancelable: true });
  Object.defineProperty(drop, "dataTransfer", { value: carrying(types) });
  act(() => void editor.view.dom.dispatchEvent(drop));
  return drop.defaultPrevented;
}

describe("the handle beside a block, before what draws it has come", () => {
  it("is asked for as soon as the page stands, and there is nothing to press until it is here", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    expect(slow.load).toHaveBeenCalledTimes(1);
    await hover(page, 1);
    expect(handle()).toBeNull();
    expect(screen.queryByRole("button", { name: "Add a block below" })).toBeNull();
    await slow.arrive();
    // It follows the pointer from now on, and asks for nothing a second time.
    await hover(page, 1);
    expect(grip()).toBeVisible();
    expect(slow.load).toHaveBeenCalledTimes(1);
  });

  it("starts nothing on a page that was closed before it came", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    act(() => page.editor.destroy());
    await slow.arrive();
    // What follows drags puts a place to drop them beside the text: there is none.
    expect(document.querySelector("[data-drop-zone]")).toBeNull();
  });

  it("moves blocks by their keys without it", () => {
    const { page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    expect(press(page, "Mod-Shift-ArrowUp")).toBe(true);
    expect(shown(page)).toEqual(["bravo", "a"]);
  });

  it("keeps blocks that are dropped from being pasted by the browser, and leaves other drops alone", () => {
    const { page } = openEarly(["a", "bravo"]);
    expect(dropOf(page, [CARRIED])).toBe(true);
    expect(dropOf(page, ["text/plain"])).toBe(false);
    expect(shown(page)).toEqual(["a", "bravo"]);
  });
});

describe("the menu of a block, asked for by its key before the handle has come", () => {
  it("says that it is loading, and opens when the handle is here", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    expect(press(page, "Mod-/")).toBe(true);
    expect(waiting()).toHaveTextContent("Loading…");
    expect(screen.queryByRole("menu")).toBeNull();
    await slow.arrive();
    await screen.findByRole("menu");
    expect(waiting()).toBeNull();
    await userEvent.click(await item("Duplicate"));
    expect(shown(page)).toEqual(["a", "bravo", "bravo"]);
  });

  it("is given up by whoever goes on writing: no menu opens under their hands", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    press(page, "Mod-/");
    type(page, "X");
    expect(waiting()).toBeNull();
    await slow.arrive();
    expect(screen.queryByRole("menu")).toBeNull();
    expect(shown(page)).toEqual(["a", "brXavo"]);
  });

  it("is given up by whoever moves the caret", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    press(page, "Mod-/");
    caretAt(page, [0, 1]);
    expect(waiting()).toBeNull();
    await slow.arrive();
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("is given up with Escape, which chooses the block as it always does", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    press(page, "Mod-/");
    expect(press(page, "Escape")).toBe(true);
    expect(waiting()).toBeNull();
    await slow.arrive();
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

describe("a handle that could not be fetched", () => {
  it("leaves the writing alone, and is asked for once more when the pointer comes to the text", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    await slow.fail();
    caretAt(page, [1, 2]);
    type(page, "X");
    expect(shown(page)).toEqual(["a", "brXavo"]);
    expect(slow.load).toHaveBeenCalledTimes(1);
    point(page);
    expect(slow.load).toHaveBeenCalledTimes(2);
    // While it is on its way, pointing again asks for nothing more.
    point(page);
    point(page, "pointerdown");
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    await hover(page, 1);
    expect(grip()).toBeVisible();
  });

  it("is asked for once more by a press on the text, as a finger makes it", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    await slow.fail();
    point(page, "pointerdown");
    expect(slow.load).toHaveBeenCalledTimes(2);
  });

  it("says so in the place of a menu that its key asked for, and opens it when it has come after all", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    press(page, "Mod-/");
    await slow.fail();
    expect(waiting()).toHaveTextContent(NO_MENU);
    // The key asks once more.
    press(page, "Mod-/");
    expect(slow.load).toHaveBeenCalledTimes(2);
    expect(waiting()).toHaveTextContent("Loading…");
    await slow.arrive();
    expect(await screen.findByRole("menu")).toBeVisible();
  });
});

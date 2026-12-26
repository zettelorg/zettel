import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { slowFormat, stopIdling } from "../format/testing";
import { NO_HEAD } from "./CodeBlockView";
import { closePagesAfterEach, openPage, shown, typeText, caretAt } from "../testing";

afterEach(() => {
  vi.unstubAllGlobals();
});
closePagesAfterEach();
beforeEach(() => {
  stopIdling();
});

const language = () => screen.queryByRole("combobox", { name: "Language" });

describe("the head of a code block, before what draws it is fetched", () => {
  it("has its room, asks for what draws it, and is there when that has come", async () => {
    const slow = slowFormat();
    const page = openPage(["codeBlock:let a = 1"], { ui: [{ loadFormat: slow.load }] });
    // A page with code needs the head: it does not wait until the browser has nothing else to do.
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(language()).not.toBeInTheDocument();
    const room = page.editor.view.dom.querySelector(".blk-part [aria-hidden=true]");
    expect(room).not.toBeNull();
    // The code is typed in meanwhile, as ever.
    caretAt(page, [0, 9]);
    typeText(page, "0");
    expect(shown(page)).toEqual(["codeBlock:let a = 10"]);
    await slow.arrive();
    expect(language()).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy code" })).toBeInTheDocument();
  });

  it("says so in its room when that could not be fetched, and tries again when asked", async () => {
    const slow = slowFormat();
    openPage(["codeBlock:let a = 1"], { ui: [{ loadFormat: slow.load }] });
    await slow.fail();
    expect(language()).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(NO_HEAD);
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    expect(language()).toBeInTheDocument();
    expect(screen.queryByText(NO_HEAD)).not.toBeInTheDocument();
  });
});

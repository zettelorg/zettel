import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { caretAt, closePagesAfterEach, openPair, press, shown, typeText } from "../../testing";
import { comes, frames, html, isSourceShown, lastFrame, openShown, ready, says } from "../testing";
import { HAS_SCRIPTS } from "./Asks";
import { LOST, QUIET, WAY_IN } from "./HtmlBlock";
import { MOST_BY_ITSELF } from "./useHeight";

closePagesAfterEach();

const framed = () => waitFor(() => expect(frames()).toHaveLength(1));
const heightOf = () => screen.getByRole("slider", { name: "Height" }).getAttribute("aria-valuenow");
const choose = async (item: string) => {
  await userEvent.click(screen.getByRole("button", { name: "HTML actions" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: item }));
};

describe("an HTML block", () => {
  it("says what it is, and gives its source to its frame", async () => {
    openShown(html("<b>a</b>"));
    await framed();
    expect(ready(lastFrame())).toEqual([[{ html: "<b>a</b>" }, "*"]]);
    expect(lastFrame().getAttribute("src")).toBe("/sandbox/still");
    expect(screen.getByText("HTML")).toBeVisible();
    comes(lastFrame());
    expect(screen.queryByText(HAS_SCRIPTS)).not.toBeInTheDocument();
  });

  it("is drawn again behind the one that is shown, once nobody types", async () => {
    const page = openShown(html("a"));
    await framed();
    comes(lastFrame());
    const [first] = frames();
    vi.useFakeTimers();
    caretAt(page, [1, 1]);
    typeText(page, "b");
    act(() => void vi.advanceTimersByTime(QUIET - 1));
    typeText(page, "c");
    act(() => void vi.advanceTimersByTime(QUIET - 1));
    expect(frames()).toEqual([first]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    vi.useRealTimers();
    expect(frames()).toHaveLength(2);
    expect(ready(lastFrame())).toEqual([[{ html: "abc" }, "*"]]);
    expect(first?.isConnected).toBe(true);
    says(lastFrame(), { is: "drawn", hasScript: false });
    expect(frames()).toHaveLength(1);
    expect(first?.isConnected).toBe(false);
  });

  it("is as high as what it shows, within limits, and as high as somebody makes it", async () => {
    const page = openShown(html("a"));
    await framed();
    comes(lastFrame(), 300);
    await waitFor(() => expect(heightOf()).toBe("300"));
    for (const [said, expected] of [
      [1e9, MOST_BY_ITSELF],
      [-5, 40],
    ] as const) {
      says(lastFrame(), { is: "height", height: said });
      await waitFor(() => expect(heightOf()).toBe(String(expected)));
    }
    const slider = screen.getByRole("slider", { name: "Height" });
    fireEvent.keyDown(slider, { key: "ArrowDown" });
    expect(page.editor.state.doc.child(1).attrs["height"]).toBe(60);
    fireEvent.keyDown(slider, { key: "End" });
    expect(lastFrame().parentElement).toHaveStyle({ blockSize: "2000px" });
    await choose("Automatic height");
    expect(page.editor.state.doc.child(1).attrs["height"]).toBeNull();
    expect(heightOf()).toBe("40");
  });

  it("says so when it could not be loaded, and tries again", async () => {
    openShown(html("a"));
    await framed();
    vi.useFakeTimers();
    lastFrame().dispatchEvent(new Event("load"));
    act(() => void vi.runAllTimers());
    vi.useRealTimers();
    expect(screen.getByText(LOST)).toBeVisible();
    const [lost] = frames();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(frames()).not.toContain(lost));
    comes(lastFrame());
    expect(screen.queryByText(LOST)).not.toBeInTheDocument();
  });

  it("is code again when somebody wants that, and shows its result again", async () => {
    const page = openShown(html("a"));
    await framed();
    await choose("Show as code");
    expect(frames()).toEqual([]);
    expect(isSourceShown(page)).toBe(true);
    expect(screen.getByRole("combobox", { name: "Language" })).toHaveTextContent("HTML");
    // The menu that was used is gone. Whoever used it goes on in the code.
    await waitFor(() => expect(page.editor.view.dom).toHaveFocus());
    typeText(page, "b");
    expect(shown(page)[1]).toBe("codeBlock:ab");
    await userEvent.click(screen.getByRole("button", { name: "Show result" }));
    expect(page.editor.view.dom).toHaveFocus();
    await framed();
  });

  it("is gone into by a button of ours, and left for the text", async () => {
    const page = openShown(html("a"));
    await framed();
    comes(lastFrame());
    const enter = screen.getByRole("button", { name: WAY_IN });
    await userEvent.click(enter);
    expect(lastFrame().inert).toBe(false);
    expect(enter).not.toBeInTheDocument();
    expect(screen.getByText("Escape leads back to the text.")).toBeVisible();
    says(lastFrame(), { is: "leave" });
    expect(screen.getByRole("button", { name: WAY_IN })).toBeVisible();
    expect(page.editor.view.dom).toHaveFocus();
    expect(page.editor.state.selection.$from.index(0)).toBe(1);
  });
});

describe("the scripts of a block", () => {
  it("do not run, and the block says so in one line that offers nothing", async () => {
    openShown(html("<p>a</p><script>1</script>"));
    await framed();
    expect(lastFrame().getAttribute("src")).toBe("/sandbox/still");
    comes(lastFrame(), 100, true);
    expect(screen.getByText(HAS_SCRIPTS)).toBeVisible();
    expect(screen.queryByRole("button", { name: /script/i })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "HTML actions" }));
    await screen.findByRole("menuitem", { name: "Show again" });
    expect(screen.queryByRole("menuitem", { name: /script/i })).not.toBeInTheDocument();
  });

  it("are said of the source that somebody sees, not of the one before it", async () => {
    const page = openShown(html("<script>1</script>"));
    await framed();
    comes(lastFrame(), 100, true);
    expect(screen.getByText(HAS_SCRIPTS)).toBeVisible();
    vi.useFakeTimers();
    caretAt(page, [1, 1]);
    typeText(page, "b");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(QUIET);
    });
    vi.useRealTimers();
    expect(screen.queryByText(HAS_SCRIPTS)).not.toBeInTheDocument();
    comes(lastFrame(), 100, false);
    expect(screen.queryByText(HAS_SCRIPTS)).not.toBeInTheDocument();
  });
});

describe("the source of a block that shows what it makes", () => {
  it("is closed, opens and closes with its button, and the caret goes with it", async () => {
    const page = openShown(html("ab"));
    expect(isSourceShown(page)).toBe(false);
    const button = screen.getByRole("button", { name: "Edit source" });
    expect(button).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(button);
    expect(isSourceShown(page)).toBe(true);
    typeText(page, "c");
    expect(shown(page)).toEqual(["above", "codeBlock:abc", "below"]);
    await userEvent.click(screen.getByRole("button", { name: "Hide source" }));
    expect(isSourceShown(page)).toBe(false);
    // The block is chosen as a whole: a letter writes over nothing, and Enter leads into it.
    typeText(page, "x");
    expect(shown(page)).toEqual(["above", "codeBlock:abc", "below"]);
    press(page, "Enter");
    expect(isSourceShown(page)).toBe(true);
    typeText(page, "d");
    expect(shown(page)).toEqual(["above", "codeBlock:abcd", "below"]);
  });

  it("opens for a caret that comes into it", () => {
    const page = openShown(html("ab"));
    caretAt(page, [0, 5]);
    expect(isSourceShown(page)).toBe(false);
    caretAt(page, [1, 1]);
    expect(isSourceShown(page)).toBe(true);
  });

  it("is open where there is nothing to show yet", () => {
    const page = openShown(html(""));
    expect(isSourceShown(page)).toBe(true);
    expect(screen.getByText(/Write or paste HTML/)).toBeVisible();
    expect(frames()).toEqual([]);
  });

  it("can be read by somebody who may not change the page", async () => {
    const page = openShown(html("ab"));
    act(() => page.editor.setEditable(false));
    expect(screen.queryByRole("slider")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Show source" }));
    expect(isSourceShown(page)).toBe(true);
  });

  it("is open or closed for each person, and what both type is there for both", () => {
    const { a, b, sync } = openPair(["x"]);
    caretAt(a, [0, 1]);
    press(a, "Enter");
    typeText(a, "/html");
    press(a, "Enter");
    typeText(a, "<p>");
    sync();
    expect(isSourceShown(a)).toBe(true);
    expect(shown(b)).toEqual(["x", "codeBlock:<p>"]);
    caretAt(b, [1, 0]);
    typeText(b, "1");
    caretAt(a, [1, 3]);
    typeText(a, "2");
    sync();
    for (const page of [a, b]) expect(shown(page)).toEqual(["x", "codeBlock:1<p>2"]);
  });
});

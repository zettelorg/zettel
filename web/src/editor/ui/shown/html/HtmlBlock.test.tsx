import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";

import { fakeFiles } from "../../files/testing";
import {
  caretAt,
  closePagesAfterEach,
  openPair,
  type OpenPage,
  press,
  shown,
  typeText,
} from "../../testing";
import {
  comes,
  frames,
  html,
  isSourceShown,
  lastFrame,
  openShown,
  ready,
  says,
  strays,
  stubLines,
} from "../testing";
import { madeId } from "../../../schema/ids";
import { keep, newYes, saysAbout, sourceOf } from "./agreed";
import { CANNOT, COULD, HAS_SCRIPTS, WHY } from "./Asks";
import { LOST, QUIET, WAY_IN } from "./HtmlBlock";
import { forgetBrowser } from "./holding";
import { MOST_BY_ITSELF } from "./useHeight";

closePagesAfterEach();
beforeEach(() => {
  stubLines();
  forgetBrowser("yes");
});
afterEach(() => forgetBrowser());

const SCRIPT = "<p>a</p><script>1</script>";
/** A page of the server, on which an answer is kept. */
const { store } = fakeFiles();
const onPage = { ui: [{ files: store }] } satisfies Parameters<typeof openShown>[1];

const framed = () => waitFor(() => expect(frames()).toHaveLength(1));
const addressIs = (address: string) =>
  waitFor(() => expect(lastFrame().getAttribute("src")).toBe(address));
const heightOf = () => screen.getByRole("slider", { name: "Height" }).getAttribute("aria-valuenow");
const run = () => screen.queryByRole("button", { name: "Run its scripts" });
/** The question after scripts were stopped, which begins with why. */
const asked = (why: string) => `${why} ${COULD.yes} ${CANNOT}`;
const yesOf = (says: ReturnType<typeof saysAbout>) => (typeof says === "object" ? says?.yes : null);
const choose = async (item: string) => {
  await userEvent.click(screen.getByRole("button", { name: "HTML actions" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: item }));
};
const write = ({ editor }: OpenPage, text: string) =>
  act(() => editor.view.dispatch(editor.state.tr.insertText(text, 8)));

/** A block with scripts to which this person says yes. */
async function agreed(): Promise<OpenPage> {
  const page = openShown(html(SCRIPT), onPage);
  await framed();
  comes(lastFrame(), 100, true);
  await userEvent.click(screen.getByRole("button", { name: "Run its scripts" }));
  await addressIs("/sandbox/html");
  comes(lastFrame());
  return page;
}

describe("an HTML block", () => {
  it("says what it is, and gives its source to its frame", async () => {
    openShown(html("<b>a</b>"));
    await framed();
    expect(ready(lastFrame()).source).toEqual({ html: "<b>a</b>", runs: false, libraries: [] });
    expect(screen.getByText("HTML")).toBeVisible();
    comes(lastFrame());
    expect(run()).not.toBeInTheDocument();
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
    expect(ready(lastFrame()).source).toMatchObject({ html: "abc" });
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
    expect(ready(lastFrame()).port.heard.at(-1)).toEqual({ isIn: true });
    expect(enter).not.toBeInTheDocument();
    expect(screen.getByText("Escape leads back to the text.")).toBeVisible();
    says(lastFrame(), { is: "leave" });
    expect(screen.getByRole("button", { name: WAY_IN })).toBeVisible();
    expect(page.editor.view.dom).toHaveFocus();
    expect(page.editor.state.selection.$from.index(0)).toBe(1);
  });
});

describe("the scripts of a block", () => {
  it("wait for a yes in every browser, which is asked in words that are true for it", async () => {
    openShown(html(SCRIPT), onPage);
    await addressIs("/sandbox/still");
    comes(lastFrame(), 100, true);
    const said = () => screen.getByText(new RegExp(HAS_SCRIPTS)).textContent;
    expect(said()).toBe(`${HAS_SCRIPTS} ${COULD.yes} ${CANNOT}`);
    act(() => forgetBrowser("no"));
    expect(said()).toBe(`${HAS_SCRIPTS} ${COULD.no} ${CANNOT}`);
    act(() => forgetBrowser("unknown"));
    expect(run()).not.toBeInTheDocument();
  });

  it("run after that, also when the page is opened again, and stop when somebody wants it", async () => {
    const page = await agreed();
    expect(run()).not.toBeInTheDocument();
    act(() => page.editor.destroy());
    openShown(html(SCRIPT), onPage);
    await addressIs("/sandbox/html");
    comes(lastFrame());
    await choose("Stop its scripts");
    await addressIs("/sandbox/still");
    comes(lastFrame(), 100, true);
    expect(run()).toBeInTheDocument();
  });

  it("wait again after any change, by whomever, and nobody is asked about a source they do not see", async () => {
    const page = await agreed();
    write(page, "x");
    await addressIs("/sandbox/still");
    // The old one stands there until the new one does. There is nothing to say yes to meanwhile.
    expect(run()).not.toBeInTheDocument();
    comes(lastFrame(), 100, true);
    expect(run()).toBeInTheDocument();
  });

  it("are not started by a yes on another page, where a block can have the same id", async () => {
    keep(sourceOf({ page: testId("PageId", 77), id: madeId("html") }, SCRIPT), newYes());
    openShown(html(SCRIPT), onPage);
    await framed();
    expect(lastFrame().getAttribute("src")).toBe("/sandbox/still");
  });

  it("are ended when they flood the page, which goes back to what stands still", async () => {
    await agreed();
    const running = lastFrame();
    // A number of its own: heavy messages stop the page long before there are many of them.
    for (let n = 0; n < 30; n++) strays(running, n);
    expect(await screen.findByText(asked(WHY.flooded))).toBeVisible();
    await addressIs("/sandbox/still");
    comes(lastFrame(), 100, true);
    await userEvent.click(screen.getByRole("button", { name: "Run its scripts" }));
    await addressIs("/sandbox/html");
  });

  it("have lost their yes when they were ended, and whoever opens the page again is asked, and told why", async () => {
    const page = await agreed();
    says(lastFrame(), { is: "height", height: 1, more: "than the empty page says" });
    expect(await screen.findByText(asked(WHY.flooded))).toBeVisible();
    act(() => page.editor.destroy());
    openShown(html(SCRIPT), onPage);
    expect(await screen.findByText(asked(WHY.flooded))).toBeVisible();
    await addressIs("/sandbox/still");
    expect(run()).toBeInTheDocument();
  });

  it("have lost their yes when they were running while a page stopped, in this tab or another", async () => {
    const page = await agreed();
    act(() => page.editor.destroy());
    const source = sourceOf({ page: store.page, id: madeId("html") }, SCRIPT);
    const yes = saysAbout(source);
    // As a page leaves it that never came to an end.
    writeStored("html-running:gone", JSON.stringify({ ...source, tab: "gone", yes: yesOf(yes) }));
    const again = openShown(html(SCRIPT), onPage);
    expect(await screen.findByText(asked(WHY.endless), {}, { timeout: 3000 })).toBeVisible();
    await addressIs("/sandbox/still");
    expect(saysAbout(source)).toBe("endless");
    await userEvent.click(screen.getByRole("button", { name: "Run its scripts" }));
    await addressIs("/sandbox/html");
    // Opened once more, they run: the yes is a new one, and the note is gone.
    act(() => again.editor.destroy());
    openShown(html(SCRIPT), onPage);
    await addressIs("/sandbox/html");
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

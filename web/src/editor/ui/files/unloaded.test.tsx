import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { NodeSelection } from "@tiptap/pm/state";
import { beforeEach, describe, expect, it } from "vitest";

import { closePagesAfterEach, press } from "../testing";
import { UNLOADED } from "./room";
import {
  attachment,
  fakeFiles,
  fileNumber,
  type FilesPage,
  line,
  openFiles,
  pageOf,
  picture,
  slowParts,
  stubPreviews,
} from "./testing";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

const cat = fileNumber(1);
const stored = { id: cat, name: "cat.png", kind: "image", size_bytes: 4 } as const;

const blockAt = ({ editor }: FilesPage, index = 0): Element => {
  const block = editor.view.dom.children.item(index);
  if (!block) throw new Error(`No block at ${index}`);
  return block;
};

/** The element React draws the inside of a block into. */
const mountOf = (page: FilesPage, index = 0): HTMLElement => {
  const mount = blockAt(page, index).querySelector<HTMLElement>(".blk-part");
  if (!mount) throw new Error("The block has no part");
  return mount;
};

/** What keeps the room of a picture: the figure and the box in it, as their styles say. */
function roomOf(page: FilesPage, index = 0) {
  const figure = mountOf(page, index).querySelector<HTMLElement>(".blk-figure");
  const box = figure?.querySelector<HTMLElement>(".blk-picture");
  if (!figure || !box) throw new Error("No room for a picture");
  return {
    tag: box.tagName,
    sized: figure.hasAttribute("data-sized"),
    unshaped: figure.hasAttribute("data-unshaped"),
    width: figure.style.inlineSize,
    box: box.getAttribute("style") ?? "",
  };
}

/** Counts the changes to the page from now on. */
function changes({ editor }: FilesPage) {
  const seen = { count: 0 };
  editor.on("transaction", ({ transaction }) => {
    if (transaction.docChanged) seen.count += 1;
  });
  return seen;
}

describe("a picture, before what draws pictures has been fetched", () => {
  it("keeps the room its block says it takes, and gets it in the same element", async () => {
    const slow = slowParts();
    const sized = picture({ fileId: cat, width: 40, naturalWidth: 800, naturalHeight: 600 });
    const page = openFiles(pageOf(sized, line("below")), fakeFiles([stored]).store, slow.lazy);
    // The page has a picture: that is what fetches them, once.
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(roomOf(page)).toEqual({
      tag: "DIV",
      sized: true,
      unshaped: false,
      width: "40%",
      box: "aspect-ratio: 800 / 600;",
    });
    const [block, mount, seen] = [blockAt(page), mountOf(page), changes(page)];
    await slow.arrive();
    // The picture is in the element that kept its room. The text was not drawn again.
    expect(blockAt(page)).toBe(block);
    expect(mountOf(page)).toBe(mount);
    expect(seen.count).toBe(0);
    const shown = within(mount).getByRole("img");
    expect(shown).toHaveAttribute("width", "800");
    expect(shown).toHaveAttribute("height", "600");
    expect(roomOf(page)).toMatchObject({ tag: "IMG", sized: true, unshaped: false, width: "40%" });
  });

  it("is no wider than it is when it has no width of its own", () => {
    const slow = slowParts();
    const shaped = picture({ fileId: cat, naturalWidth: 320, naturalHeight: 200 });
    const page = openFiles(pageOf(shaped), fakeFiles([stored]).store, slow.lazy);
    expect(roomOf(page)).toEqual({
      tag: "DIV",
      sized: false,
      unshaped: false,
      width: "",
      box: "aspect-ratio: 320 / 200; inline-size: 320px;",
    });
  });

  it("gets the shape of a photograph when nobody has seen it yet", async () => {
    const slow = slowParts();
    const page = openFiles(pageOf(picture({ fileId: cat })), fakeFiles([stored]).store, slow.lazy);
    expect(roomOf(page)).toEqual({ tag: "DIV", sized: false, unshaped: true, width: "", box: "" });
    await slow.arrive();
    // As the picture itself, until it has loaded.
    expect(roomOf(page)).toMatchObject({ tag: "IMG", sized: false, unshaped: true });
  });

  it("keeps the room of the button for one that is still to be chosen", async () => {
    const slow = slowParts();
    const page = openFiles(pageOf(picture()), fakeFiles().store, slow.lazy);
    const room = mountOf(page).firstElementChild;
    expect(room).toHaveClass("blk-file-empty");
    expect(room?.tagName).toBe("DIV");
    await slow.arrive();
    expect(screen.getByRole("button", { name: "Add an image" })).toHaveClass("blk-file-empty");
  });

  it("keeps one row for one that only has its words, as on a page without files", async () => {
    const slow = slowParts();
    const page = openFiles(pageOf(picture({ fileId: cat, alt: "A cat" })), null, slow.lazy);
    const room = mountOf(page).firstElementChild;
    expect(room).toHaveClass("blk-file-missing");
    expect(room).toHaveTextContent("A cat");
    await slow.arrive();
    expect(mountOf(page).firstElementChild).toHaveClass("blk-file-missing");
  });
});

describe("a file, before what draws files has been fetched", () => {
  it("keeps the height of its row with its name, and gets its row in the same element", async () => {
    const slow = slowParts();
    const named = attachment({ fileId: cat, name: "plan\u202e.pdf" });
    const page = openFiles(pageOf(named), fakeFiles([stored]).store, slow.lazy);
    expect(slow.load).toHaveBeenCalledTimes(1);
    const [mount, room] = [mountOf(page), mountOf(page).firstElementChild];
    expect(room).toHaveClass("blk-file-missing");
    // Without what turns the words after it around.
    expect(room?.textContent).toBe("plan.pdf");
    await slow.arrive();
    expect(mountOf(page)).toBe(mount);
    expect(mount.firstElementChild).toHaveClass("blk-file");
    expect(within(mount).getByRole("link", { name: "Download plan.pdf" })).toBeInTheDocument();
  });
});

describe("pictures and files that could not be fetched", () => {
  it("keep their room and say so, and are fetched again when somebody asks", async () => {
    const slow = slowParts();
    const sized = picture({ fileId: cat, width: 40, naturalWidth: 800, naturalHeight: 600 });
    const blocks = pageOf(sized, attachment({ fileId: cat, name: "plan.pdf" }));
    const page = openFiles(blocks, fakeFiles([stored]).store, slow.lazy);
    await slow.fail();
    expect(screen.getAllByText(UNLOADED)).toHaveLength(2);
    expect(roomOf(page)).toMatchObject({ tag: "DIV", sized: true, width: "40%" });
    expect(roomOf(page).box).toContain("aspect-ratio: 800 / 600;");
    expect(mountOf(page, 1).firstElementChild).toHaveClass("blk-file-missing");
    const [again] = screen.getAllByRole("button", { name: "Try again" });
    if (!again) throw new Error("Nothing offers to try again");
    await userEvent.click(again);
    expect(slow.load).toHaveBeenCalledTimes(2);
    // While it is asked for, every block shows that it is.
    for (const button of screen.getAllByRole("button", { name: "Try again" })) {
      expect(button).toHaveAttribute("aria-busy", "true");
    }
    await slow.arrive();
    expect(screen.queryByText(UNLOADED)).toBeNull();
    expect(within(mountOf(page)).getByRole("img")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Download plan.pdf" })).toBeInTheDocument();
  });

  it("are not asked for again by every block that is drawn", async () => {
    const slow = slowParts();
    const page = openFiles(pageOf(picture({ fileId: cat }), line("a")), null, slow.lazy);
    await slow.fail();
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.insert(0, state.schema.node("file", { id: "late" })));
    });
    expect(screen.getAllByText(UNLOADED)).toHaveLength(2);
    expect(slow.load).toHaveBeenCalledTimes(1);
  });

  it("let the keyboard into the block, back out of it, and on to what is drawn when it has come", async () => {
    const slow = slowParts();
    const page = openFiles(pageOf(picture(), line("a")), fakeFiles().store, slow.lazy);
    await slow.fail();
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, 0)));
      view.focus();
    });
    expect(press(page, "Enter")).toBe(true);
    const again = screen.getByRole("button", { name: "Try again" });
    expect(again).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(page.editor.view.dom).toHaveFocus();
    expect(page.editor.state.selection).toBeInstanceOf(NodeSelection);
    press(page, "Enter");
    await userEvent.keyboard("{Enter}");
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    // The button that asked is gone. The keyboard is on the one that stands in the block now.
    expect(screen.getByRole("button", { name: "Add an image" })).toHaveFocus();
  });
});

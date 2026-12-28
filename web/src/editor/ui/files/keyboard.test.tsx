import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { NodeSelection } from "@tiptap/pm/state";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { StoredFile } from "@/api/types";

import { closePagesAfterEach, shown } from "../testing";
import {
  attachment,
  fakeFiles,
  fileNumber,
  type FilesPage,
  line,
  openFiles,
  pageOf,
  picture,
  png,
  refusal,
  settle,
  stubPreviews,
} from "./testing";
import { upload } from "./uploads";
import { madeId } from "../../schema/ids";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

/** A page with a picture between two lines, whose file is on its way. */
function sending() {
  const files = fakeFiles();
  const page = openFiles(pageOf(line("a"), picture(), line("b", "last")), files.store);
  act(() => upload(page.doc, files.store, madeId("pic"), png()));
  return { files, page };
}

/** The same, when the file could not be sent. */
async function failed() {
  const all = sending();
  act(() => all.files.pending[0]?.fail(refusal()));
  await settle();
  return all;
}

const button = (name: string): HTMLElement => screen.getByRole("button", { name });

/** Presses the button with the keyboard on it, as Tab and Enter do. */
async function pressByKey(name: string): Promise<void> {
  button(name).focus();
  await userEvent.keyboard("{Enter}");
  await settle();
}

const hasChosenBlock = ({ editor }: FilesPage): boolean =>
  editor.view.hasFocus() && editor.state.selection instanceof NodeSelection;

describe("the keyboard on a control that goes away", () => {
  it("is on Cancel after Try again was pressed by a key", async () => {
    await failed();
    await pressByKey("Try again");
    expect(button("Cancel")).toHaveFocus();
  });

  it("is on the button that chooses a file after Cancel was pressed by a key", async () => {
    sending();
    await pressByKey("Cancel");
    expect(button("Add an image")).toHaveFocus();
  });

  it("is in the text after Remove, also in a browser whose buttons a mouse does not focus", async () => {
    const { page } = await failed();
    fireEvent.click(button("Remove"));
    await settle();
    expect(shown(page)).toEqual(["a", "b"]);
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("is in the text after a button was pressed with the mouse", async () => {
    const { page } = await failed();
    await userEvent.click(button("Try again"));
    await settle();
    expect(button("Cancel")).toBeInTheDocument();
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(page.editor.state.selection).not.toBeInstanceOf(NodeSelection);
  });

  it("is on the picture, chosen in the text, when the file arrives under Cancel", async () => {
    const { files, page } = sending();
    button("Cancel").focus();
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    expect(hasChosenBlock(page)).toBe(true);
    expect(page.editor.state.selection.from).toBe(3);
  });

  it("is on the file, chosen in the text, when asking again has found it", async () => {
    const cat: StoredFile = { id: fileNumber(7), name: "cat.png", kind: "image", size_bytes: 9 };
    const files = fakeFiles([cat]);
    vi.mocked(files.store.list).mockRejectedValueOnce(new TypeError("network error"));
    const page = openFiles(pageOf(attachment({ fileId: cat.id, name: cat.name })), files.store);
    await settle();
    await pressByKey("Try again");
    await settle();
    expect(screen.getByRole("link", { name: "Download cat.png" })).toBeInTheDocument();
    expect(hasChosenBlock(page)).toBe(true);
  });

  it("is in the text when somebody deletes the block under it", async () => {
    const { page } = sending();
    button("Cancel").focus();
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.delete(3, 4));
    });
    await settle();
    expect(shown(page)).toEqual(["a", "b"]);
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("is given back to the text by Escape", () => {
    const { page } = sending();
    button("Cancel").focus();
    fireEvent.keyDown(button("Cancel"), { key: "Escape" });
    expect(hasChosenBlock(page)).toBe(true);
  });

  it("is not taken back by a block that it has left", async () => {
    const { files, page } = sending();
    button("Cancel").focus();
    button("Cancel").blur();
    await settle();
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(page.editor.view.hasFocus()).toBe(false);
    expect(document.body).toHaveFocus();
  });

  it("is not taken from whoever has it by the time the control is gone", async () => {
    sending();
    const elsewhere = document.createElement("input");
    document.body.append(elsewhere);
    button("Cancel").focus();
    act(() => {
      button("Cancel").click();
      elsewhere.focus();
    });
    await settle();
    expect(button("Add an image")).toBeInTheDocument();
    expect(elsewhere).toHaveFocus();
  });
});

describe("the handle for the width", () => {
  function shownPicture() {
    const page = openFiles(
      pageOf(line("a"), picture({ fileId: fileNumber(7), width: 80 })),
      fakeFiles().store,
    );
    const handle = screen.getByRole("slider", { name: "Width" });
    const room = handle.closest(".blk-figure-room");
    if (!room) throw new Error("The picture has no room");
    Object.assign(room, { getBoundingClientRect: () => ({ left: 100, right: 500, width: 400 }) });
    return { page, handle };
  }

  const widthOf = ({ editor }: FilesPage): unknown => editor.state.doc.child(1).attrs["width"];

  it("gives the keyboard to the text when it was pulled with the mouse", () => {
    const { page, handle } = shownPicture();
    fireEvent.pointerDown(handle, { pointerId: 1, clientX: 420 });
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 300 });
    expect(handle).not.toHaveFocus();
    fireEvent.pointerUp(handle, { pointerId: 1, clientX: 300 });
    expect(widthOf(page)).toBe(50);
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("keeps the keyboard when it is worked with the arrow keys", () => {
    const { page, handle } = shownPicture();
    handle.focus();
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(widthOf(page)).toBe(70);
    expect(handle).toHaveFocus();
  });

  it("changes nothing when the browser takes the pull over", () => {
    const { page, handle } = shownPicture();
    fireEvent.pointerDown(handle, { pointerId: 1, clientX: 420 });
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 300 });
    expect(handle).toHaveAttribute("aria-valuenow", "50");
    fireEvent.pointerCancel(handle, { pointerId: 1 });
    expect(handle).toHaveAttribute("aria-valuenow", "80");
    expect(page.editor.view.hasFocus()).toBe(true);
    // The pointer that is let go afterwards belongs to no pull.
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 200 });
    fireEvent.pointerUp(handle, { pointerId: 1, clientX: 200 });
    expect(widthOf(page)).toBe(80);
  });
});

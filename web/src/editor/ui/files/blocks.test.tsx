import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { NodeSelection } from "@tiptap/pm/state";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { StoredFile } from "@/api/types";

import { UNPLAYED } from "@/ui/shown/media/Player";

import { closePagesAfterEach, shown } from "../testing";
import { NOT_HERE } from "./pieces";
import {
  attachment,
  fakeFiles,
  fileNumber,
  type FilesPage,
  line,
  openFiles,
  pageOf,
  pdf,
  picture,
  png,
  refusal,
  REFUSED,
  settle,
  stubPreviews,
} from "./testing";

closePagesAfterEach();

let revoked: ReturnType<typeof stubPreviews>;
beforeEach(() => {
  revoked = stubPreviews();
});

const attrsOf = ({ editor }: FilesPage, index = 0) => editor.state.doc.child(index).attrs;

/** Counts the changes to the page from now on. */
function changes({ editor }: FilesPage) {
  const seen = { count: 0 };
  editor.on("transaction", ({ transaction }) => {
    if (transaction.docChanged) seen.count += 1;
  });
  return seen;
}

/** Chooses a file in the picker that a button has just opened. */
async function chooseFile(file: File): Promise<void> {
  const input = document.querySelector<HTMLInputElement>('input[type="file"]');
  if (!input) throw new Error("No picker is open");
  await userEvent.upload(input, file);
}

describe("a picture that is still to be chosen", () => {
  it("is a button that opens the picker for pictures, and the file goes into that block", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(picture()), files.store);
    await userEvent.click(screen.getByRole("button", { name: "Add an image" }));
    expect(document.querySelector('input[type="file"]')).toHaveAttribute("accept", "image/*");
    await chooseFile(png());
    const bar = screen.getByRole("progressbar", { name: "Uploading cat.png" });
    expect(bar).toHaveAttribute("aria-valuenow", "0");
    // The picture is shown from the browser's own copy until the server has it.
    expect(screen.getByRole("img")).toHaveAttribute("src", "blob:preview-0");
    act(() => files.pending[0]?.progress(2));
    expect(bar).toHaveAttribute("aria-valuenow", "50");
    expect(screen.getByText("50%")).toBeInTheDocument();
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(attrsOf(page)).toMatchObject({ id: "pic", fileId: fileNumber(100) });
    expect(screen.getByRole("img")).toHaveAttribute(
      "src",
      `/files/${fileNumber(100)}?disposition=inline`,
    );
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(revoked).toHaveBeenCalledWith("blob:preview-0");
  });

  it("shows only its text in a document without files", () => {
    openFiles(
      pageOf(picture(), picture({ id: "p2", alt: "A cat" }), attachment({ name: "a.pdf" })),
      null,
    );
    expect(screen.queryByRole("button", { name: "Add an image" })).toBeNull();
    expect(screen.getByText("Image")).toBeInTheDocument();
    expect(screen.getByText("A cat")).toBeInTheDocument();
    expect(screen.getByText("a.pdf")).toBeInTheDocument();
    expect(screen.getAllByText(NOT_HERE)).toHaveLength(3);
  });
});

describe("an upload", () => {
  async function started(file = png()) {
    const files = fakeFiles();
    const page = openFiles(pageOf(line("a"), picture(), line("b", "last")), files.store);
    await userEvent.click(screen.getByRole("button", { name: "Add an image" }));
    await chooseFile(file);
    const [upload] = files.pending;
    if (!upload) throw new Error("Nothing is being sent");
    return { files, page, upload };
  }

  it("that ends after its block was deleted changes nothing", async () => {
    const { page, upload } = await started();
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.delete(3, 4));
    });
    expect(shown(page)).toEqual(["a", "b"]);
    const seen = changes(page);
    act(() => {
      upload.finish();
    });
    await settle();
    expect(seen.count).toBe(0);
    expect(shown(page)).toEqual(["a", "b"]);
  });

  it("can be stopped, which leaves the block as it was and the page unchanged", async () => {
    const { page, upload } = await started();
    const seen = changes(page);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await settle();
    expect(upload.signal.aborted).toBe(true);
    expect(seen.count).toBe(0);
    expect(screen.getByRole("button", { name: "Add an image" })).toBeInTheDocument();
    expect(revoked).toHaveBeenCalledWith("blob:preview-0");
  });

  it("that fails says why, and can be tried again with the same file", async () => {
    const { files, page, upload } = await started();
    const refused = new ApiError(413, "POST failed", {
      code: "quota_exceeded",
      message: "the workspace has no room for this file",
      field: null,
      made: null,
    });
    act(() => upload.fail(refused));
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("The workspace has no room for this file");
    expect(attrsOf(page, 1)["fileId"]).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(files.pending[1]?.file).toBe(upload.file);
    expect(screen.getByRole("progressbar")).toBeInTheDocument();
    act(() => {
      files.pending[1]?.finish();
    });
    await settle();
    expect(attrsOf(page, 1)["fileId"]).toBe(fileNumber(100));
  });

  it("that fails can be given up, which removes its block", async () => {
    const { page, upload } = await started();
    act(() => upload.fail(refusal()));
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent(REFUSED);
    await userEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(shown(page)).toEqual(["a", "b"]);
  });

  it("of a file shows no picture, and gives the block the name the server stored", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(attachment()), files.store);
    await userEvent.click(screen.getByRole("button", { name: "Add a file" }));
    expect(document.querySelector('input[type="file"]')).not.toHaveAttribute("accept");
    await chooseFile(pdf("plan.pdf"));
    expect(screen.getByRole("progressbar", { name: "Uploading plan.pdf" })).toBeInTheDocument();
    expect(screen.queryByRole("img")).toBeNull();
    act(() => {
      files.pending[0]?.finish({ name: "plan_.pdf" });
    });
    await settle();
    expect(attrsOf(page)).toMatchObject({ fileId: fileNumber(100), name: "plan_.pdf" });
    const get = screen.getByRole("link", { name: "Download plan_.pdf" });
    expect(get).toHaveAttribute("href", `/files/${fileNumber(100)}?disposition=attachment`);
    expect(get).toHaveAttribute("download", "plan_.pdf");
    expect(screen.getByText("8 bytes")).toBeInTheDocument();
  });
});

describe("a file that is not on this page", () => {
  const cat: StoredFile = {
    id: fileNumber(7),
    name: "cat.png",
    kind: "image",
    size_bytes: 1_250_000,
  };

  it("shows the description of a picture that cannot be loaded, once the page has said it has no such file", async () => {
    const files = fakeFiles();
    openFiles(pageOf(picture({ fileId: fileNumber(7), alt: "A cat on a roof" })), files.store);
    const image = screen.getByRole("img", { name: "A cat on a roof" });
    expect(image).toHaveAttribute("loading", "lazy");
    // A picture that loads asks nobody.
    expect(files.store.list).not.toHaveBeenCalled();
    fireEvent.error(image);
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.getByText("A cat on a roof")).toBeInTheDocument();
    expect(screen.queryByText(NOT_HERE)).toBeNull();
    await settle();
    await settle();
    expect(files.store.list).toHaveBeenCalledTimes(2);
    expect(screen.getByText("A cat on a roof")).toBeInTheDocument();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
  });

  it("shows the name of a file that the page does not list, once it has asked again", async () => {
    const files = fakeFiles([cat]);
    openFiles(
      pageOf(
        attachment({ fileId: fileNumber(7), name: "cat.png" }),
        attachment({ id: "x", fileId: fileNumber(8), name: "gone.pdf" }),
      ),
      files.store,
    );
    // Until the server has said which files there are, each counts as there.
    expect(screen.getByRole("link", { name: "Download gone.pdf" })).toBeInTheDocument();
    await settle();
    await settle();
    expect(files.store.list).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("link", { name: "Download gone.pdf" })).toBeNull();
    expect(screen.getByText("gone.pdf")).toBeInTheDocument();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Download cat.png" })).toBeInTheDocument();
    expect(screen.getByText("1.3 MB")).toBeInTheDocument();
  });

  it("plays a film and a sound above its row, from the address that shows it, and nothing else", async () => {
    const film = { ...cat, id: fileNumber(7), name: "Trip.webm", kind: "video" } as const;
    const sound = { ...cat, id: fileNumber(8), name: "Memo.m4a", kind: "audio" } as const;
    const text = { ...cat, id: fileNumber(9), name: "Plan.pdf", kind: "document" } as const;
    const { page } = openFiles(
      pageOf(
        attachment({ fileId: film.id, name: film.name }),
        attachment({ id: "s", fileId: sound.id, name: sound.name }),
        attachment({ id: "t", fileId: text.id, name: text.name }),
      ),
      fakeFiles([film, sound, text]).store,
    );
    await settle();
    const played = [...page.editor.view.dom.querySelectorAll("video, audio")];
    expect(played.map((one) => [one.localName, one.getAttribute("src")])).toEqual([
      ["video", `/files/${film.id}?disposition=inline`],
      ["audio", `/files/${sound.id}?disposition=inline`],
    ]);
    for (const one of played) {
      expect(one).toHaveAttribute("controls");
      expect(one).not.toHaveAttribute("autoplay");
    }
    expect(screen.getByRole("link", { name: "Download Trip.webm" })).toBeInTheDocument();
    // What the browser cannot play says so, and is still there to be saved.
    fireEvent.error(screen.getByLabelText("Trip.webm"));
    expect(screen.getByText(UNPLAYED)).toBeInTheDocument();
    expect(screen.queryByLabelText("Trip.webm")).toBeNull();
    expect(screen.getByRole("link", { name: "Download Trip.webm" })).toBeInTheDocument();
  });

  it("takes an id that is none for no file", () => {
    openFiles(pageOf(picture({ fileId: "../../etc/passwd", alt: "Odd" })), fakeFiles().store);
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
  });
});

describe("the width of a picture", () => {
  function shownPicture(attrs: Record<string, unknown> = {}) {
    const page = openFiles(pageOf(picture({ fileId: fileNumber(7), ...attrs })), fakeFiles().store);
    return { page, handle: screen.getByRole("slider", { name: "Width" }) };
  }

  it("is changed by the arrow keys, five percent and one attribute at a time", () => {
    const { page, handle } = shownPicture();
    expect(handle).toHaveAttribute("aria-valuenow", "100");
    const seen = changes(page);
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(attrsOf(page)["width"]).toBe(95);
    expect(seen.count).toBe(1);
    expect(handle).toHaveAttribute("aria-valuenow", "95");
    expect(handle).toHaveAttribute("aria-valuetext", "95 percent");
    fireEvent.keyDown(handle, { key: "Home" });
    expect(attrsOf(page)["width"]).toBe(10);
    fireEvent.keyDown(handle, { key: "ArrowDown" });
    expect(attrsOf(page)["width"]).toBe(10);
    fireEvent.keyDown(handle, { key: "End" });
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(attrsOf(page)["width"]).toBe(100);
    expect(seen.count).toBe(3);
    expect(shown(page)).toEqual(["image:"]);
  });

  it("follows the handle while it is dragged, and is written once when it is let go", () => {
    const { page, handle } = shownPicture({ width: 80 });
    const room = handle.closest(".blk-figure-room");
    if (!room) throw new Error("The picture has no room");
    Object.assign(room, { getBoundingClientRect: () => ({ left: 100, right: 500, width: 400 }) });
    const seen = changes(page);
    fireEvent.pointerDown(handle, { pointerId: 1, clientX: 420 });
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 300 });
    expect(handle).toHaveAttribute("aria-valuenow", "50");
    expect(handle.closest("figure")).toHaveStyle({ inlineSize: "50%" });
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 0 });
    expect(handle).toHaveAttribute("aria-valuenow", "10");
    expect(seen.count).toBe(0);
    fireEvent.pointerUp(handle, { pointerId: 1, clientX: 0 });
    expect(seen.count).toBe(1);
    expect(attrsOf(page)["width"]).toBe(10);
    act(() => {
      page.editor.commands.undo();
    });
    expect(attrsOf(page)["width"]).toBe(80);
  });
});

describe("the description of a picture", () => {
  it("is written when the field is left, and not while a word is composed", async () => {
    const page = openFiles(pageOf(picture({ fileId: fileNumber(7) })), fakeFiles().store);
    const field = screen.getByRole("textbox", { name: "Description" });
    await userEvent.type(field, "A cat");
    expect(attrsOf(page)["alt"]).toBeNull();
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    expect(attrsOf(page)["alt"]).toBeNull();
    fireEvent.blur(field);
    expect(attrsOf(page)["alt"]).toBe("A cat");
    expect(screen.getByRole("img", { name: "A cat" })).toBeInTheDocument();
  });

  it("is written when the window goes with the field still open", async () => {
    const page = openFiles(pageOf(picture({ fileId: fileNumber(7) })), fakeFiles().store);
    await userEvent.type(screen.getByRole("textbox", { name: "Description" }), "A cat");
    fireEvent(window, new Event("pagehide"));
    expect(attrsOf(page)["alt"]).toBe("A cat");
  });

  it("is kept by Enter and dropped by Escape, and both give the keyboard back to the text", async () => {
    const page = openFiles(
      pageOf(picture({ fileId: fileNumber(7), alt: "Old" })),
      fakeFiles().store,
    );
    const field = screen.getByRole("textbox", { name: "Description" });
    await userEvent.clear(field);
    await userEvent.type(field, "New{Escape}");
    expect(attrsOf(page)["alt"]).toBe("Old");
    expect(page.editor.view.hasFocus()).toBe(true);
    await userEvent.clear(field);
    await userEvent.type(field, "Newer{Enter}");
    expect(attrsOf(page)["alt"]).toBe("Newer");
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(page.editor.state.selection).toBeInstanceOf(NodeSelection);
  });
});

describe("the keyboard", () => {
  it("gets into a chosen picture with Enter and out of it with Escape", () => {
    const page = openFiles(
      pageOf(line("a"), picture({ fileId: fileNumber(7) })),
      fakeFiles().store,
    );
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, 3)));
      view.focus();
    });
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    act(() => {
      page.editor.view.dom.dispatchEvent(enter);
    });
    expect(enter.defaultPrevented).toBe(true);
    const handle = screen.getByRole("slider", { name: "Width" });
    expect(handle).toHaveFocus();
    expect(shown(page)).toEqual(["a", "image:"]);
    fireEvent.keyDown(handle, { key: "Escape" });
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(within(page.editor.view.dom).getByRole("img")).toBeInTheDocument();
  });

  it("leaves Enter alone in the text", () => {
    const page = openFiles(pageOf(line("a")), fakeFiles().store);
    act(() => {
      page.editor.commands.focus("end");
    });
    const spy = vi.fn();
    page.editor.on("transaction", spy);
    act(() => {
      page.editor.view.dom.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }),
      );
    });
    expect(shown(page)).toEqual(["a", ""]);
  });
});

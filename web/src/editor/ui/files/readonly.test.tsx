import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { caretAt, closePagesAfterEach, shown, typeText } from "../testing";
import { insertFiles, pickFiles } from "./place";
import {
  attachment,
  fakeFiles,
  fileNumber,
  type FilesPage,
  line,
  openFiles,
  pageOf,
  pasteFiles,
  pdf,
  picture,
  png,
  refusal,
  REFUSED,
  settle,
  stubPreviews,
} from "./testing";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

const attrsOf = ({ editor }: FilesPage, index: number) => editor.state.doc.child(index).attrs;

function readOnly(page: FilesPage): void {
  act(() => {
    page.editor.setEditable(false);
  });
}

describe("a page that may only be read", () => {
  it("shows its pictures and files, and nothing that would change them", () => {
    const files = fakeFiles();
    const page = openFiles(
      pageOf(
        picture({ fileId: fileNumber(7), alt: "A cat", width: 60 }),
        picture({ id: "empty" }),
        attachment({ fileId: fileNumber(8), name: "plan.pdf" }),
        attachment({ id: "none" }),
      ),
      files.store,
    );
    expect(screen.getByRole("slider", { name: "Width" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Description" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add an image" })).toBeInTheDocument();
    readOnly(page);
    expect(screen.queryByRole("slider")).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Description" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Add an image" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Add a file" })).toBeNull();
    // What is there to be read stays: the picture at its width, the file and the way to get it.
    const image = screen.getByRole("img", { name: "A cat" });
    expect(image.closest("figure")).toHaveStyle({ inlineSize: "60%" });
    expect(screen.getByRole("link", { name: "Download plan.pdf" })).toBeInTheDocument();
    expect(screen.getByText("No image yet")).toBeInTheDocument();
    expect(screen.getByText("No file yet")).toBeInTheDocument();
  });

  it("opens no picker, makes no block and sends no file", () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(line("a")), files.store);
    readOnly(page);
    act(() => pickFiles(page.editor, page.context, "image"));
    expect(document.querySelector('input[type="file"]')).toBeNull();
    act(() => insertFiles(page.editor, page.context, [png()]));
    expect(shown(page)).toEqual(["a"]);
    expect(files.pending).toHaveLength(0);
  });

  it("keeps a failed upload as it is: neither sent again nor removed", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(line("a"), line("", "empty")), files.store);
    caretAt(page, [1, 0]);
    pasteFiles(page, [pdf()]);
    act(() => files.pending[0]?.fail(refusal()));
    await settle();
    readOnly(page);
    expect(screen.getByRole("alert")).toHaveTextContent(REFUSED);
    expect(screen.getByRole("button", { name: "Try again" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Remove" })).toBeDisabled();
    expect(shown(page)).toEqual(["a", "file:", ""]);
  });
});

describe("each change of a picture or a file is a step of undo of its own", () => {
  /** A line that has just been written in, and a picture below it. */
  function written(attrs: Record<string, unknown> = {}) {
    const page = openFiles(
      pageOf(line("milk"), picture({ fileId: fileNumber(7), ...attrs })),
      fakeFiles().store,
    );
    caretAt(page, [0, 4]);
    typeText(page, " and bread");
    return page;
  }

  function undo({ editor }: FilesPage): void {
    act(() => {
      editor.commands.undo();
    });
  }

  it("the description", async () => {
    const page = written();
    const field = screen.getByRole("textbox", { name: "Description" });
    await userEvent.type(field, "A cat");
    fireEvent.blur(field);
    expect(attrsOf(page, 1)["alt"]).toBe("A cat");
    undo(page);
    expect(attrsOf(page, 1)["alt"]).toBeNull();
    expect(shown(page)).toEqual(["milk and bread", "image:"]);
  });

  it("the place on its line", async () => {
    const page = written({ align: "center" });
    await userEvent.click(screen.getByRole("button", { name: "Left" }));
    expect(attrsOf(page, 1)["align"]).toBeNull();
    undo(page);
    expect(attrsOf(page, 1)["align"]).toBe("center");
    expect(shown(page)).toEqual(["milk and bread", "image:"]);
  });

  it("the width", () => {
    const page = written({ width: 80 });
    fireEvent.keyDown(screen.getByRole("slider", { name: "Width" }), { key: "ArrowLeft" });
    expect(attrsOf(page, 1)["width"]).toBe(75);
    undo(page);
    expect(attrsOf(page, 1)["width"]).toBe(80);
    expect(shown(page)).toEqual(["milk and bread", "image:"]);
  });

  it("giving up a failed upload, which removes its block wherever it is by then", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(line("milk"), line("", "empty")), files.store);
    caretAt(page, [1, 0]);
    pasteFiles(page, [png()]);
    act(() => files.pending[0]?.fail(refusal()));
    await settle();
    caretAt(page, [0, 4]);
    typeText(page, " and bread");
    await userEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(shown(page)).toEqual(["milk and bread", ""]);
    undo(page);
    expect(shown(page)).toEqual(["milk and bread", "image:", ""]);
  });
});

describe("the name of a file", () => {
  /** Reads as "photoexe.png" where the mark that turns the text around is obeyed. */
  const turned = "photo\u202egnp.exe";

  it("is shown without the characters that turn it around, and apart from the words around it", () => {
    const files = fakeFiles();
    openFiles(
      pageOf(attachment({ fileId: fileNumber(7), name: turned }), line("", "empty")),
      files.store,
    );
    const get = screen.getByRole("link", { name: "Download photognp.exe" });
    expect(get).toHaveAttribute("download", "photognp.exe");
    const name = screen.getByText("photognp.exe");
    expect(name.tagName).toBe("BDI");
    expect(name.textContent).toBe("photognp.exe");
  });

  it("is cleaned the same way while the file is sent, and when it could not be", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(line("a"), line("", "empty")), files.store);
    caretAt(page, [1, 0]);
    pasteFiles(page, [pdf(`a\u0007b${turned}`)]);
    expect(screen.getByRole("progressbar", { name: "Uploading abphotognp.exe" })).toBeVisible();
    expect(screen.getByText("abphotognp.exe").tagName).toBe("BDI");
    act(() => files.pending[0]?.fail(refusal()));
    await settle();
    expect(screen.getByRole("group", { name: "abphotognp.exe was not uploaded" })).toBeVisible();
  });
});

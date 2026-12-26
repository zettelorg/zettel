import { act, screen } from "@testing-library/react";
import { beforeEach, expect, it } from "vitest";

import { caretAt, closePagesAfterEach, openStored, type OpenPage } from "../testing";
import {
  fakeFiles,
  fileNumber,
  line,
  openFiles,
  pageOf,
  pasteFiles,
  picture,
  png,
  settle,
  stubPreviews,
} from "./testing";
import { recordOf } from "./record";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

const attrsOf = ({ editor }: OpenPage, index: number) => editor.state.doc.child(index).attrs;

it("tells a picture how large it is when its file arrives, and that is no step of undo", async () => {
  const files = fakeFiles();
  const page = openStored(pageOf(line("one"), line("", "empty")), { ui: [{ files: files.store }] });
  caretAt(page, [1, 0]);
  pasteFiles(page, [png()]);
  // The browser has read the picture while it is on its way.
  const [preview] = [...recordOf(page.doc).uploads.get().values()].flatMap((upload) =>
    upload.is === "uploading" && upload.preview !== null ? [upload.preview] : [],
  );
  recordOf(page.doc).shapes.set(preview ?? "", { width: 640, height: 480 });
  act(() => {
    files.pending[0]?.finish();
  });
  await settle();
  expect(attrsOf(page, 1)).toMatchObject({
    fileId: fileNumber(100),
    naturalWidth: 640,
    naturalHeight: 480,
  });
  // One undo takes the whole block away, and nothing is left of it that names a file or a size.
  act(() => {
    page.editor.commands.undo();
  });
  expect(page.editor.state.doc.children.map((node) => node.type.name)).toEqual([
    "textBlock",
    "textBlock",
  ]);
});

it("leaves a picture without a size when nobody has read it, and a file always", async () => {
  const files = fakeFiles();
  const page = openStored(pageOf(line("one"), line("", "empty")), { ui: [{ files: files.store }] });
  caretAt(page, [1, 0]);
  pasteFiles(page, [png()]);
  act(() => {
    files.pending[0]?.finish();
  });
  await settle();
  expect(attrsOf(page, 1)).toMatchObject({ fileId: fileNumber(100), naturalWidth: null });
});

it("keeps the room of a picture that has not loaded, from what its block says", () => {
  const stored = picture({ fileId: fileNumber(7), naturalWidth: 640, naturalHeight: 480 });
  openFiles(pageOf(stored), fakeFiles().store);
  const image = screen.getByRole("img");
  expect(image).toHaveAttribute("width", "640");
  expect(image).toHaveAttribute("height", "480");
  expect(image).toHaveAttribute("loading", "lazy");
});

import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { StoredFile } from "@/api/types";

import { closePagesAfterEach } from "../testing";
import { AGAIN_SOON, NOT_HERE } from "./pieces";
import { UNCHECKED } from "./standing";
import {
  fakeFiles,
  type FakeFiles,
  fileNumber,
  type FilesPage,
  openFiles,
  pageOf,
  picture,
  png,
  refusal,
  REFUSED,
  settle,
  stubPreviews,
} from "./testing";
import { upload, uploadsOf } from "./uploads";
import { madeId } from "../../schema/ids";

closePagesAfterEach();

let revoked: ReturnType<typeof stubPreviews>;
beforeEach(() => {
  // Only the clock of the waits: React and the promises of a test keep the real one.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  revoked = stubPreviews();
});

const pass = (ms: number): void => {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
};

const broken = (): TypeError => new TypeError("POST failed: network error");

const tooOften = (seconds: number | null): ApiError =>
  new ApiError(
    429,
    "POST failed",
    { code: "rate_limited", message: "too many uploads", field: null, made: null },
    seconds,
  );

describe("an upload that fails in a way that may pass", () => {
  function started() {
    const files = fakeFiles();
    const page = openFiles(pageOf(picture()), files.store);
    act(() => upload(page.doc, files.store, madeId("pic"), png()));
    return { files, page };
  }

  /** Lets the try that was made at that place fail, and the block be drawn again. */
  async function fail(files: FakeFiles, at: number, error: unknown): Promise<void> {
    act(() => files.pending[at]?.fail(error));
    await settle();
  }

  it("is sent again by itself after longer and longer waits, three times, and then says why", async () => {
    const { files, page } = started();
    const waits = [1_000, 3_000, 10_000];
    for (const [tries, wait] of waits.entries()) {
      await fail(files, tries, broken());
      // It is still on its way: the picture stays, and whoever holds the document keeps it.
      expect(screen.getByText(AGAIN_SOON)).toBeInTheDocument();
      expect(screen.getByRole("img")).toHaveAttribute("src", "blob:preview-0");
      expect(uploadsOf(page.doc).pending()).toBe(1);
      pass(wait - 1);
      expect(files.pending).toHaveLength(tries + 1);
      pass(1);
      expect(files.pending).toHaveLength(tries + 2);
      expect(screen.queryByText(AGAIN_SOON)).toBeNull();
      expect(screen.getByText("0%")).toBeInTheDocument();
    }
    expect(revoked).not.toHaveBeenCalled();
    await fail(files, 3, broken());
    expect(screen.getByRole("alert")).toHaveTextContent("Could not reach the server");
    expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
    expect(uploadsOf(page.doc).pending()).toBe(0);
    pass(60_000);
    expect(files.pending).toHaveLength(4);
  });

  it("leaves a server that is asked too often alone for as long as it says", async () => {
    const { files, page } = started();
    await fail(files, 0, tooOften(7));
    pass(6_999);
    expect(files.pending).toHaveLength(1);
    pass(1);
    expect(files.pending).toHaveLength(2);
    // One that names no time is asked again as soon as a broken connection would be.
    await fail(files, 1, tooOften(null));
    pass(3_000);
    expect(files.pending).toHaveLength(3);
    act(() => {
      files.pending[2]?.finish();
    });
    await settle();
    expect(page.editor.state.doc.child(0).attrs["fileId"]).toBe(fileNumber(100));
  });

  it("is not sent again when the answer would be the same", async () => {
    const { files } = started();
    await fail(files, 0, refusal());
    expect(screen.getByRole("alert")).toHaveTextContent(REFUSED);
    pass(60_000);
    expect(files.pending).toHaveLength(1);
  });

  it("is the person's at once when the server wants to be left alone for long", async () => {
    const { files } = started();
    await fail(files, 0, tooOften(3_600));
    expect(screen.getByRole("alert")).toHaveTextContent("Too many uploads");
    expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
    pass(3_600_000);
    expect(files.pending).toHaveLength(1);
  });

  it("is not sent again when it is stopped at the moment it fails", async () => {
    const { files } = started();
    act(() => {
      files.pending[0]?.fail(broken());
      screen.getByRole("button", { name: "Cancel" }).click();
    });
    await settle();
    expect(screen.getByRole("button", { name: "Add an image" })).toBeInTheDocument();
    pass(60_000);
    expect(files.pending).toHaveLength(1);
  });

  it("is not sent again once it was stopped, or its document is gone", async () => {
    const { files, page } = started();
    await fail(files, 0, broken());
    act(() => screen.getByRole("button", { name: "Cancel" }).click());
    expect(screen.getByRole("button", { name: "Add an image" })).toBeInTheDocument();
    expect(revoked).toHaveBeenCalledWith("blob:preview-0");
    pass(60_000);
    expect(files.pending).toHaveLength(1);
    act(() => upload(page.doc, files.store, madeId("pic"), png()));
    await fail(files, 1, broken());
    act(() => {
      page.editor.destroy();
      page.doc.destroy();
    });
    pass(60_000);
    expect(files.pending).toHaveLength(2);
  });
});

const cat: StoredFile = { id: fileNumber(7), name: "cat.png", kind: "image", size_bytes: 9 };

/** A page with a picture of the file that the page has, or does not have. */
function shownPicture(listed: StoredFile[] = [cat]) {
  const files = fakeFiles(listed);
  const page = openFiles(pageOf(picture({ fileId: cat.id, alt: "A cat" })), files.store);
  return { files, page };
}

/** The picture does not load, and the page answers what it knows of the file. */
async function breakPicture(): Promise<void> {
  fireEvent.error(screen.getByRole("img"));
  await settle();
  await settle();
}

describe("a picture that does not load", () => {
  it("is forgotten when the block names another file", async () => {
    const { page } = shownPicture([]);
    await breakPicture();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.setNodeAttribute(0, "fileId", fileNumber(8)));
    });
    expect(screen.getByRole("img")).toHaveAttribute("src", expect.stringContaining(fileNumber(8)));
  });

  it("is loaded again by itself after longer and longer waits, and then offers to try again", async () => {
    const { files } = shownPicture();
    for (const wait of [1_000, 3_000, 10_000]) {
      await breakPicture();
      expect(screen.queryByRole("img")).toBeNull();
      expect(screen.getByRole("status")).toHaveTextContent(AGAIN_SOON);
      pass(wait - 1);
      expect(screen.queryByRole("img")).toBeNull();
      pass(1);
      expect(screen.getByRole("img", { name: "A cat" })).toBeInTheDocument();
    }
    await breakPicture();
    expect(screen.getByText("This picture could not be loaded")).toBeInTheDocument();
    pass(60_000);
    expect(screen.queryByRole("img")).toBeNull();
    // The page was asked once whether it has the file, and never for the file itself.
    expect(files.store.list).toHaveBeenCalledTimes(1);
    act(() => screen.getByRole("button", { name: "Try again" }).click());
    expect(screen.getByRole("img", { name: "A cat" })).toBeInTheDocument();
    // Asked for by hand, it has all its tries again.
    await breakPicture();
    expect(screen.getByRole("status")).toHaveTextContent(AGAIN_SOON);
  });

  it("is not on this page at once when the page has no such file, and is not loaded again", async () => {
    shownPicture([]);
    await breakPicture();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
    pass(60_000);
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("is not on this page at once when the server will not say which files there are", async () => {
    const { files } = shownPicture();
    vi.mocked(files.store.list).mockRejectedValue(new ApiError(403, "GET failed"));
    await breakPicture();
    expect(screen.getByText(NOT_HERE)).toBeInTheDocument();
    pass(60_000);
    expect(screen.queryByRole("img")).toBeNull();
    expect(files.store.list).toHaveBeenCalledTimes(1);
  });

  it("is loaded again by itself when the server cannot be asked, and then says so", async () => {
    const { files } = shownPicture();
    vi.mocked(files.store.list).mockRejectedValue(broken());
    for (const wait of [1_000, 3_000, 10_000]) {
      await breakPicture();
      expect(screen.queryByText(UNCHECKED)).toBeNull();
      pass(wait);
    }
    await breakPicture();
    expect(screen.getByText(UNCHECKED)).toBeInTheDocument();
    expect(screen.queryByText(NOT_HERE)).toBeNull();
    expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
  });
});

/** Says how large the picture is, as a browser does once it has it, and that it has loaded. */
function load(image: HTMLElement, width: number, height: number): void {
  Object.defineProperties(image, {
    naturalWidth: { configurable: true, value: width },
    naturalHeight: { configurable: true, value: height },
  });
  fireEvent.load(image);
}

const figure = (): HTMLElement | null => screen.getByRole("img").closest("figure");

const roomOf = (page: FilesPage) => page.record.shapes;

describe("the room for a picture", () => {
  it("is asked of the browser before the address is given, so that it loads only near what is seen", () => {
    shownPicture();
    const names = Array.from(screen.getByRole("img").attributes, ({ name }) => name);
    expect(screen.getByRole("img")).toHaveAttribute("loading", "lazy");
    expect(names.indexOf("loading")).toBeLessThan(names.indexOf("src"));
  });

  it("is that of a photograph until the picture was seen once, and its own from then on", () => {
    const { page } = shownPicture();
    expect(figure()).toHaveAttribute("data-unshaped");
    expect(screen.getByRole("img")).not.toHaveAttribute("width");
    load(screen.getByRole("img"), 640, 480);
    expect(figure()).not.toHaveAttribute("data-unshaped");
    expect(roomOf(page).get(cat.id)).toEqual({ width: 640, height: 480 });
    // Drawn anew, before it has loaded again: the room is kept.
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.insert(0, state.doc.child(0).copy()).delete(1, 2));
    });
    expect(figure()).not.toHaveAttribute("data-unshaped");
    expect(screen.getByRole("img")).toHaveAttribute("width", "640");
    expect(screen.getByRole("img")).toHaveAttribute("height", "480");
  });

  it("is the browser's to give once a picture without a size of its own has loaded", () => {
    const { page } = shownPicture();
    load(screen.getByRole("img"), 0, 0);
    expect(figure()).not.toHaveAttribute("data-unshaped");
    expect(roomOf(page).size).toBe(0);
  });

  it("is the same before and after the picture has arrived on the server", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(picture()), files.store);
    act(() => upload(page.doc, files.store, madeId("pic"), png()));
    expect(figure()).toHaveAttribute("data-unshaped");
    load(screen.getByRole("img"), 300, 200);
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(screen.getByRole("img")).toHaveAttribute("src", expect.stringContaining("/files/"));
    expect(figure()).not.toHaveAttribute("data-unshaped");
    expect(screen.getByRole("img")).toHaveAttribute("width", "300");
    expect(roomOf(page).has("blob:preview-0")).toBe(false);
  });
});

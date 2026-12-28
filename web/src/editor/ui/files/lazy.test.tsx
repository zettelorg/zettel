import { act } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { passFilesOn, uploadsOf } from "../index";
import { closePagesAfterEach, openStored } from "../testing";
import * as fileParts from "./fileParts";
import { type FileParts, passWith, sharedFiles, uploadsWith } from "./lazy";
import {
  fakeFiles,
  line,
  openFiles,
  openLines,
  pageOf,
  pasteFiles,
  picture,
  png,
  settle,
  slowParts,
  stubPreviews,
} from "./testing";
import { upload } from "./uploads";
import { madeId } from "../../schema/ids";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

describe("what draws pictures and files, fetched when it is first needed", () => {
  it("is asked for once, and says how far that is", async () => {
    const slow = slowParts();
    const { lazy } = slow;
    expect(lazy.state.get()).toEqual({ is: "unasked" });
    expect(lazy.here()).toBeNull();
    lazy.want();
    lazy.want();
    lazy.demand();
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(lazy.state.get()).toEqual({ is: "fetching" });
    await slow.arrive();
    expect(lazy.here()).toBe(fileParts);
    expect(lazy.state.get()).toEqual({ is: "here", parts: fileParts });
    lazy.demand();
    expect(slow.load).toHaveBeenCalledTimes(1);
  });

  it("does what waited for it in its order, before anybody is told that it is here", async () => {
    const slow = slowParts();
    const { lazy } = slow;
    const done: string[] = [];
    lazy.state.subscribe(() => done.push(`told ${lazy.state.get().is}`));
    lazy.whenHere(() => done.push("first"));
    lazy.whenHere(() => done.push(`second, here: ${String(lazy.here() === fileParts)}`));
    const giveUp = lazy.whenHere(() => done.push("given up"));
    giveUp();
    // One that is given up while the others have their turn has none either.
    const stops: (() => void)[] = [];
    lazy.whenHere(() => stops.forEach((stop) => stop()));
    stops.push(lazy.whenHere(() => done.push("given up by the one before")));
    // Waiting alone fetches nothing.
    expect(slow.load).not.toHaveBeenCalled();
    lazy.demand();
    await slow.arrive();
    expect(done).toEqual(["told fetching", "first", "second, here: true", "told here"]);
    // From then on at once.
    lazy.whenHere((parts: FileParts) => done.push(String(parts === fileParts)));
    expect(done.at(-1)).toBe("true");
  });

  it("tells whoever cannot wait that it did not come, and keeps the others for the next try", async () => {
    const slow = slowParts();
    const { lazy } = slow;
    const [patient, lost, served] = [vi.fn(), vi.fn(), vi.fn()];
    lazy.whenHere(patient);
    lazy.whenHere(served, lost);
    lazy.demand();
    await slow.fail();
    expect(lazy.state.get()).toEqual({ is: "failed" });
    expect(lost).toHaveBeenCalledTimes(1);
    // A page that only has a picture does not ask again by itself. A person does.
    lazy.want();
    expect(slow.load).toHaveBeenCalledTimes(1);
    lazy.demand();
    expect(lazy.state.get()).toEqual({ is: "retrying" });
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    expect(patient).toHaveBeenCalledTimes(1);
    expect(served).not.toHaveBeenCalled();
    expect(lost).toHaveBeenCalledTimes(1);
  });

  it("is the file of its own that a page fetches when nothing else is said", () => {
    expect(sharedFiles.here()).toBe(fileParts);
  });
});

describe("the uploads of a document, asked before pictures and files are fetched", () => {
  it("are none, and a subscriber hears of the file that waited once it is on its way", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["a"], files.store, slow.lazy);
    const uploads = uploadsWith(slow.lazy, page.doc);
    const told = vi.fn();
    const stop = uploads.subscribe(told);
    expect(uploads.pending()).toBe(0);
    // Asking fetches nothing: a page without pictures and files stays without.
    expect(slow.load).not.toHaveBeenCalled();
    pasteFiles(page, [png()]);
    // One who begins to listen after the file was given hears of it all the same.
    const late = vi.fn();
    uploads.subscribe(late);
    expect(uploads.pending()).toBe(0);
    expect(told).not.toHaveBeenCalled();
    await slow.arrive();
    expect(uploads.pending()).toBe(1);
    expect(told).toHaveBeenCalled();
    expect(late).toHaveBeenCalledTimes(1);
    told.mockClear();
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(uploads.pending()).toBe(0);
    expect(told).toHaveBeenCalled();
    told.mockClear();
    stop();
    act(() => upload(page.doc, files.store, madeId("b0"), png()));
    expect(told).not.toHaveBeenCalled();
    expect(uploads.pending()).toBe(1);
  });

  it("tell a subscriber nothing when nothing is on its way by then, or when it has stopped", async () => {
    const slow = slowParts();
    const page = openLines(["a"], fakeFiles().store, slow.lazy);
    const uploads = uploadsWith(slow.lazy, page.doc);
    const [told, stopped] = [vi.fn(), vi.fn()];
    uploads.subscribe(told);
    uploads.subscribe(stopped)();
    slow.lazy.demand();
    await slow.arrive();
    expect(told).not.toHaveBeenCalled();
    act(() => upload(page.doc, fakeFiles().store, madeId("b0"), png()));
    expect(told).toHaveBeenCalled();
    expect(stopped).not.toHaveBeenCalled();
  });

  it("are those of the document once they are fetched, for whoever asks through the editor's door", () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(picture(), line("a")), files.store);
    const told = vi.fn();
    const stop = uploadsOf(page.doc).subscribe(told);
    act(() => upload(page.doc, files.store, madeId("pic"), png()));
    expect(uploadsOf(page.doc).pending()).toBe(1);
    expect(told).toHaveBeenCalledTimes(1);
    stop();
  });
});

describe("a document that is given up for another one of the same page", () => {
  it("hands on nothing before pictures and files are fetched, and fetches nothing for it", () => {
    const slow = slowParts();
    const page = pageOf(picture(), line("a"));
    const [old, next] = [openStored(page), openStored(page, { clientId: 200 })];
    expect(() => passWith(slow.lazy, old.doc, next.doc)).not.toThrow();
    expect(slow.load).not.toHaveBeenCalled();
  });

  it("hands on what is on its way once they are", () => {
    const files = fakeFiles();
    const page = pageOf(picture(), line("a"));
    const [old, next] = [openStored(page), openStored(page, { clientId: 200 })];
    act(() => upload(old.doc, files.store, madeId("pic"), png()));
    passFilesOn(old.doc, next.doc);
    expect(uploadsOf(next.doc).pending()).toBe(1);
  });
});

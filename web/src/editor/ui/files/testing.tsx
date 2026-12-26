import type { JSONContent } from "@tiptap/core";
import { act, render } from "@testing-library/react";
import { vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { FileId, StoredFile } from "@/api/types";
import { testId } from "@/test/ids";

import { storedPage } from "../../fuzz/seed";
import { BlockPortals, createPortals } from "../blocks/portals";
import { type OpenPage, openPair, openStored, pageFrom } from "../testing";
import { createFiles, type FilesContext } from "./context";
import { filePlugin } from "./fileBlocks";
import { type PageRecord, recordOf } from "./record";
import type { FileStore } from "./store";

/** An upload that the test ends when it wants to. */
interface Pending {
  file: File;
  signal: AbortSignal;
  progress: (sent: number) => void;
  finish: (stored?: Partial<StoredFile>) => StoredFile;
  fail: (error: unknown) => void;
}

/** The files of a page without a server. `listed` is what the page has. */
export function fakeFiles(listed: StoredFile[] = []) {
  const pending: Pending[] = [];
  let made = 100;
  const store: FileStore = {
    page: testId("PageId", 1),
    url: (file, disposition) => `/files/${file}?disposition=${disposition}`,
    upload: (file, on, signal) =>
      new Promise<StoredFile>((resolve, reject) => {
        signal.addEventListener("abort", () => reject(new DOMException("stopped", "AbortError")));
        pending.push({
          file,
          signal,
          progress: on.progress,
          fail: reject,
          finish: (stored = {}) => {
            const id = testId("FileId", made++);
            const kind = file.type.startsWith("image/") ? "image" : "document";
            const whole = { id, name: file.name, kind, size_bytes: file.size, ...stored } as const;
            listed.push(whole);
            resolve(whole);
            return whole;
          },
        });
      }),
    list: vi.fn(() => Promise.resolve([...listed])),
    copy: () => Promise.resolve([]),
  };
  return { store, pending, listed };
}

export type FakeFiles = ReturnType<typeof fakeFiles>;

/** A failure that would be the same next time: nothing is sent again by itself after it. */
export const refusal = (): ApiError => new ApiError(500, "POST failed");
export const REFUSED = "Something went wrong on the server";

/** A paste as the browser sends it: files, and the HTML that came with them. jsdom has no such event. */
export function pasteFiles({ editor }: OpenPage, files: File[], html = ""): boolean {
  const event = new Event("paste", { cancelable: true });
  const clipboardData = { files, getData: (type: string) => (type === "text/html" ? html : "") };
  Object.assign(event, { clipboardData });
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
  return event.defaultPrevented;
}

/** The file that each block of the page names. */
export const filesOf = ({ editor }: OpenPage): unknown[] =>
  editor.state.doc.children.map((node): unknown => node.attrs["fileId"] ?? null);

/** jsdom keeps no pictures in memory. */
export function stubPreviews() {
  const revoked = vi.fn<(url: string) => void>();
  let made = 0;
  Object.assign(URL, { createObjectURL: () => `blob:preview-${made++}`, revokeObjectURL: revoked });
  return revoked;
}

export interface FilesPage extends OpenPage {
  context: FilesContext;
  /** What the document knows of its files, and what is on its way to it. */
  record: PageRecord;
}

/** Gives an open page its pictures and files. */
function withFiles(page: OpenPage, files: FileStore | null): FilesPage {
  const context = createFiles(files);
  const portals = createPortals();
  act(() => {
    // In place of the one the page was opened with, so that the test can look into the uploads.
    page.editor.unregisterPlugin("fileBlocks");
    page.editor.registerPlugin(filePlugin(page.editor, context, portals), (added, all) => [
      added,
      ...all,
    ]);
  });
  render(<BlockPortals portals={portals} />);
  return { ...page, context, record: recordOf(page.doc) };
}

export const openFiles = (page: Uint8Array, files: FileStore | null): FilesPage =>
  withFiles(openStored(page), files);

export const openLines = (lines: readonly string[], files: FileStore | null): FilesPage =>
  openFiles(pageFrom(lines), files);

/** Two people on one page, with the same files behind both. */
export function openFilesPair(lines: readonly string[], files: FileStore) {
  const { a, b, sync } = openPair(lines);
  return { a: withFiles(a, files), b: withFiles(b, files), sync };
}

export const picture = (attrs: Record<string, unknown> = {}): JSONContent => ({
  type: "image",
  attrs: { id: "pic", ...attrs },
});

export const attachment = (attrs: Record<string, unknown> = {}): JSONContent => ({
  type: "file",
  attrs: { id: "att", ...attrs },
});

export const line = (text: string, id = "line"): JSONContent => ({
  type: "textBlock",
  attrs: { id },
  content: text === "" ? [] : [{ type: "text", text }],
});

export const pageOf = (...blocks: JSONContent[]): Uint8Array => storedPage(blocks);

export const png = (name = "cat.png", bytes = "abcd"): File =>
  new File([bytes], name, { type: "image/png" });

export const pdf = (name = "plan.pdf", bytes = "abcdefgh"): File =>
  new File([bytes], name, { type: "application/pdf" });

export const fileNumber = (n: number): FileId => testId("FileId", n);

/** Lets the promises of an upload run, and React draw what they changed. */
export const settle = (): Promise<void> => act(async () => Promise.resolve().then(() => undefined));

import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { ApiErrorCode, StoredFile } from "@/api/types";
import { uploadFile } from "@/api/upload";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { Toaster } from "@/ui";

import { pageFiles } from "./pageFiles";

vi.mock("@/api/upload", () => ({ uploadFile: vi.fn() }));

const workspace = testId("WorkspaceId", 1);
const page = testId("PageId", 2);
const other = testId("PageId", 3);
const file = testId("FileId", 4);
const another = testId("FileId", 5);
const FILES = "/api/workspaces/{workspace_id}/pages/{page_id}/files";
const stored: StoredFile = { id: file, name: "cat.png", kind: "image", size_bytes: 3 };

const refusal = (code: ApiErrorCode, message: string) =>
  new ApiError(413, "POST failed", { code, message, field: null, made: null });

describe("the files of a page on the server", () => {
  it("are loaded from the address of the page, shown or saved as asked", () => {
    const files = pageFiles(workspace, page);
    expect(files.page).toBe(page);
    const address = `/api/workspaces/${workspace}/pages/${page}/files/${file}`;
    expect(files.url(file, "inline")).toBe(`${address}?disposition=inline`);
    expect(files.url(file, "attachment")).toBe(`${address}?disposition=attachment`);
  });

  it("are listed, and copied from another page by their ids", async () => {
    const api = mockApi({
      [`GET ${FILES}`]: ({ query }) =>
        query["after"] === undefined
          ? { items: [stored], next: file }
          : { items: [{ ...stored, id: another }], next: null },
      [`POST ${FILES}/copy`]: () => listOf([{ from: file, file: stored }]),
    });
    const files = pageFiles(workspace, page);
    await expect(files.list()).resolves.toEqual([stored, { ...stored, id: another }]);
    expect(api.calls(`GET ${FILES}`)[1]).toMatchObject({ query: { after: file } });
    await expect(files.copy(other, [file])).resolves.toEqual([{ from: file, file: stored }]);
    expect(api.calls(`POST ${FILES}/copy`)[0]).toMatchObject({
      path: { workspace_id: workspace, page_id: page },
      body: { from_page_id: other, file_ids: [file] },
    });
  });

  it("are uploaded to that page, with what the upload tells", async () => {
    vi.mocked(uploadFile).mockResolvedValue(stored);
    const on = { progress: () => undefined };
    const { signal } = new AbortController();
    const sent = new File(["abc"], "cat.png");
    await expect(pageFiles(workspace, page).upload(sent, on, signal)).resolves.toBe(stored);
    expect(uploadFile).toHaveBeenCalledWith(workspace, page, sent, on, signal);
  });

  it.each([
    ["quota_exceeded", "the workspace has no room for this file"],
    ["payload_too_large", "the file is larger than a file may be"],
  ] as const)("say %s at the edge of the window, and fail all the same", async (code, message) => {
    render(<Toaster />);
    const error = refusal(code, message);
    vi.mocked(uploadFile).mockRejectedValue(error);
    await act(async () => {
      const upload = pageFiles(workspace, page).upload(
        new File(["abc"], "cat.png"),
        { progress: () => undefined },
        new AbortController().signal,
      );
      await expect(upload).rejects.toBe(error);
    });
    // A toast that interrupts is there twice: to be seen, and to be read out at once.
    expect((await screen.findAllByText("cat.png was not uploaded")).length).toBeGreaterThan(0);
    const sentence = message.charAt(0).toUpperCase() + message.slice(1);
    expect(screen.getAllByText(sentence).length).toBeGreaterThan(0);
  });

  it("leave any other failure to the block", async () => {
    render(<Toaster />);
    mockApi({ [`GET ${FILES}`]: () => apiFailure("forbidden") });
    vi.mocked(uploadFile).mockRejectedValue(new TypeError("network error"));
    const files = pageFiles(workspace, page);
    const upload = files.upload(
      new File(["abc"], "dog.png"),
      { progress: () => undefined },
      new AbortController().signal,
    );
    await expect(upload).rejects.toBeInstanceOf(TypeError);
    expect(screen.queryByText("dog.png was not uploaded")).toBeNull();
    await expect(files.list()).rejects.toBeInstanceOf(ApiError);
  });
});

import { afterEach, describe, expect, it, vi } from "vitest";

import { mockApi } from "../test/api-mock";
import { testId } from "../test/ids";
import { ApiError, errorMessage } from "./errors";
import { limits } from "./limits";
import type { ApiErrorBody, FileId, StoredFile } from "./types";
import { uploadFile, uploadName } from "./upload";

/** The upload that the code under test started last. A test plays the server with it. */
class FakeUpload {
  static last: FakeUpload | null = null;

  readonly upload: { onprogress: ((event: { loaded: number }) => void) | null } = {
    onprogress: null,
  };
  readonly sent: { method: string; url: string; headers: Record<string, string>; body: unknown } = {
    method: "",
    url: "",
    headers: {},
    body: null,
  };
  status = 0;
  statusText = "";
  responseText = "";
  private answerHeaders: Record<string, string> = {};
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onabort: (() => void) | null = null;
  onloadend: (() => void) | null = null;

  constructor() {
    FakeUpload.last = this;
  }

  open(method: string, url: string): void {
    Object.assign(this.sent, { method, url });
  }

  setRequestHeader(name: string, value: string): void {
    this.sent.headers[name] = value;
  }

  getResponseHeader(name: string): string | null {
    return this.answerHeaders[name] ?? null;
  }

  send(body: unknown): void {
    this.sent.body = body;
  }

  abort(): void {
    this.onabort?.();
    this.onloadend?.();
  }

  progress(loaded: number): void {
    this.upload.onprogress?.({ loaded });
  }

  answer(status: number, body: unknown, headers: Record<string, string> = {}): void {
    this.status = status;
    this.responseText = typeof body === "string" ? body : JSON.stringify(body);
    this.answerHeaders = headers;
    this.onload?.();
    this.onloadend?.();
  }

  breakOff(): void {
    this.onerror?.();
    this.onloadend?.();
  }
}

const workspace = testId("WorkspaceId", 1);
const page = testId("PageId", 2);
const stored: StoredFile = {
  id: testId("FileId", 3),
  name: "cat.png",
  kind: "image",
  size_bytes: 3,
};

function start(name = "cat.png", signal = new AbortController().signal) {
  vi.stubGlobal("XMLHttpRequest", FakeUpload);
  const progress = vi.fn<(sent: number) => void>();
  const file = new File(["abc"], name, { type: "image/png" });
  const done = uploadFile(workspace, page, file, { progress }, signal);
  const sent = FakeUpload.last;
  if (!sent) throw new Error("nothing was sent");
  return { done, sent, progress, file };
}

const failure = (done: Promise<unknown>): Promise<unknown> =>
  done.then(
    () => new Error("it did not fail"),
    (error: unknown) => error,
  );

afterEach(() => {
  FakeUpload.last = null;
});

describe("uploadFile", () => {
  it("posts the bytes to the page's files, under the file's name, and answers with the file", async () => {
    const { done, sent, file } = start("my cat & dog.png");
    expect(sent.sent.method).toBe("POST");
    expect(sent.sent.url).toBe(
      `/api/workspaces/${workspace}/pages/${page}/files?name=my%20cat%20%26%20dog.png`,
    );
    const { "Change-Key": key, ...others } = sent.sent.headers;
    expect(others).toEqual({
      Accept: "application/json",
      "Content-Type": "application/octet-stream",
    });
    // So that the server stores it once if the browser sends it twice.
    expect(key).toMatch(/^[0-9a-f-]{36}$/);
    expect(sent.sent.body).toBe(file);
    sent.answer(201, stored);
    await expect(done).resolves.toEqual(stored);
  });

  it("answers with the file that is there when only the answer got lost", async () => {
    const other = { ...stored, id: testId("FileId", 9) };
    const route = "GET /api/workspaces/{workspace_id}/pages/{page_id}/files";
    const api = mockApi({
      [route]: ({ query }) =>
        query["after"] === other.id
          ? { files: [stored], next: null }
          : { files: [other], next: other.id },
    });
    const lost = (file_id: FileId): ApiErrorBody => ({
      code: "already_done",
      message: "done",
      field: null,
      made: { kind: "file", file_id },
    });
    const { done, sent } = start();
    sent.answer(409, lost(stored.id));
    await expect(done).resolves.toEqual(stored);
    expect(api.calls(route)).toHaveLength(2);

    const second = start();
    second.sent.answer(409, lost(testId("FileId", 77)));
    const gone = await failure(second.done);
    expect(errorMessage(gone)).toMatch(/^This was done, but the answer got lost/);
  });

  it("sends three at a time, which is what the server takes from one person", async () => {
    const all = Array.from({ length: 3 }, () => start());
    FakeUpload.last = null;
    expect(() => start()).toThrow("nothing was sent");
    all[0]?.sent.answer(201, stored);
    await all[0]?.done;
    const fourth = await vi.waitUntil(() => FakeUpload.last);
    for (const { sent } of [...all.slice(1), { sent: fourth }]) sent.answer(201, stored);
    await Promise.all(all.map(({ done }) => done));
  });

  it("tells how many bytes have gone", () => {
    const { sent, progress } = start();
    sent.progress(1);
    sent.progress(3);
    expect(progress.mock.calls).toEqual([[1], [3]]);
  });

  it("cuts a name that is longer than the server takes, between characters", () => {
    const long = "🙂".repeat(limits.file_name_chars + 5);
    expect(Array.from(uploadName(long))).toHaveLength(limits.file_name_chars);
    expect(uploadName(long).endsWith("🙂")).toBe(true);
    expect(uploadName("a.txt")).toBe("a.txt");
  });

  it("fails with the server's code, status and wait for an answer that is not 2xx", async () => {
    const { done, sent } = start();
    const body: ApiErrorBody = {
      code: "quota_exceeded",
      message: "The workspace is full",
      field: null,
      made: null,
    };
    sent.answer(413, body, { "Retry-After": "30" });
    const error = await failure(done);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 413, code: "quota_exceeded", retryAfter: 30 });
    expect(error).toHaveProperty(
      "message",
      `POST /api/workspaces/${workspace}/pages/${page}/files failed: 413 quota_exceeded: The workspace is full`,
    );
  });

  it("fails without a code for an answer that is not from the server", async () => {
    const { done, sent } = start();
    sent.answer(502, "<html>Bad gateway</html>");
    const error = await failure(done);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 502, code: null });
  });

  it("fails with an error that is no answer when the connection breaks", async () => {
    const { done, sent } = start();
    sent.breakOff();
    const error = await failure(done);
    expect(error).toBeInstanceOf(TypeError);
    // The words for a failure know it as the same thing a `fetch` without an answer is.
    expect(errorMessage(error)).toBe(
      "Could not reach the server. Check your connection and try again.",
    );
  });

  it("stops when the signal says so, and says that it was stopped", async () => {
    const stopper = new AbortController();
    const { done } = start("cat.png", stopper.signal);
    stopper.abort();
    await expect(failure(done)).resolves.toMatchObject({ name: "AbortError" });
  });

  it("sends nothing for a signal that has stopped already", async () => {
    const stopper = new AbortController();
    stopper.abort();
    vi.stubGlobal("XMLHttpRequest", FakeUpload);
    const file = new File(["abc"], "cat.png");
    const done = uploadFile(workspace, page, file, { progress: () => undefined }, stopper.signal);
    await expect(failure(done)).resolves.toMatchObject({ name: "AbortError" });
    expect(FakeUpload.last).toBeNull();
  });
});

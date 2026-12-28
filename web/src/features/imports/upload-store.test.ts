import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { Import } from "@/api/types";
import type { UploadWatch } from "@/api/upload";
import { runErasers } from "@/lib/erasers";
import { testId, testTime } from "@/test/ids";
import type * as Ui from "@/ui";
import { showToast } from "@/ui";

import { Uploads, type UploadState } from "./upload-store";

vi.mock("@/ui", async (original) => ({
  ...(await original<typeof Ui>()),
  showToast: vi.fn(() => "toast"),
}));

const workspace = testId("WorkspaceId", 1);
const elsewhere = testId("WorkspaceId", 2);
const analysing: Import = {
  id: testId("ImportId", 4),
  file: { is: "shown", name: "notes.zip" },
  created_at: testTime("2026-12-26T10:00:00Z"),
  by: null,
  status: { is: "analysing" },
};
const file = new File([new Uint8Array(1000)], "notes.zip");

/** The network, played by the test: it says how far the upload is, and how it ends. */
function network() {
  const sent: { watch: UploadWatch; signal: AbortSignal; file: File }[] = [];
  let settle: { resolve: (stored: Import) => void; reject: (error: unknown) => void } | null = null;
  const send = (_w: unknown, sentFile: File, watch: UploadWatch, signal: AbortSignal) =>
    new Promise<Import>((resolve, reject) => {
      sent.push({ watch, signal, file: sentFile });
      settle = { resolve, reject };
      signal.addEventListener("abort", () => reject(new DOMException("stopped", "AbortError")));
    });
  return {
    send,
    sent,
    progress: (bytes: number) => sent.at(-1)?.watch.progress(bytes),
    answer: (stored: Import) => settle?.resolve(stored),
    fail: (error: unknown) => settle?.reject(error),
  };
}

const open = vi.fn<() => void>();

function begin() {
  const net = network();
  const uploads = new Uploads(net.send);
  const seen: UploadState["is"][] = [];
  uploads.subscribe(() => seen.push(uploads.get().is));
  uploads.start(workspace, file, open);
  return { net, uploads, seen };
}

const leaving = () => {
  const event = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented;
};

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(async () => {
  await runErasers();
  vi.useRealTimers();
});

describe("the upload of an export", () => {
  it("says how many bytes of how many have gone", () => {
    const { net, uploads } = begin();
    expect(uploads.get()).toMatchObject({ is: "sending", name: "notes.zip", size: 1000, sent: 0 });
    net.progress(400);
    expect(uploads.get()).toMatchObject({ is: "sending", sent: 400 });
  });

  it("holds the import once the server has all of it, for the screen to take", async () => {
    const { net, uploads } = begin();
    net.progress(1000);
    // Every byte has gone, and nothing is stored yet as far as anybody knows.
    expect(uploads.get().is).toBe("sending");
    net.answer(analysing);
    await vi.advanceTimersByTimeAsync(0);
    expect(uploads.get()).toEqual({ is: "stored", workspace, stored: analysing });
    uploads.clear(workspace);
    expect(uploads.get()).toEqual({ is: "idle" });
  });

  it("stops when the person says so, and says that they did", async () => {
    const { net, uploads } = begin();
    net.progress(300);
    uploads.stop();
    await vi.advanceTimersByTimeAsync(0);
    expect(net.sent[0]?.signal.aborted).toBe(true);
    expect(uploads.get()).toMatchObject({ is: "ended", end: { why: "stopped" }, sent: 300 });
  });

  it("says that the connection broke, with how far it had come", async () => {
    const { net, uploads } = begin();
    net.progress(700);
    net.fail(new TypeError("POST failed: network error"));
    await vi.advanceTimersByTimeAsync(0);
    expect(uploads.get()).toMatchObject({
      is: "ended",
      end: { why: "broken" },
      sent: 700,
      size: 1000,
    });
  });

  it("keeps the server's refusal for the screen to put into words", async () => {
    const { net, uploads } = begin();
    const refusal = new ApiError(409, "one at a time", {
      code: "import_running",
      message: "one at a time",
      field: null,
      made: null,
    });
    net.fail(refusal);
    await vi.advanceTimersByTimeAsync(0);
    expect(uploads.get()).toMatchObject({ is: "ended", end: { why: "refused", error: refusal } });
  });

  it("sends one export at a time", () => {
    const { net, uploads } = begin();
    uploads.start(workspace, new File(["x"], "other.zip"), open);
    expect(net.sent).toHaveLength(1);
    expect(uploads.get()).toMatchObject({ name: "notes.zip" });
  });

  it("notes the bytes once a second while none arrive, so that a stall shows", async () => {
    const { net, uploads } = begin();
    net.progress(100);
    await vi.advanceTimersByTimeAsync(12_000);
    const state = uploads.get();
    if (state.is !== "sending") throw new Error("not sending");
    const [first, last] = [state.samples[0], state.samples.at(-1)];
    expect(last?.sent).toBe(100);
    // No further back than the speed is measured over.
    expect((last?.at ?? 0) - (first?.at ?? 0)).toBeLessThanOrEqual(11_000);
    expect((last?.at ?? 0) - (first?.at ?? 0)).toBeGreaterThanOrEqual(9_000);
  });

  it("asks before the window is closed while it runs, and not before or after", async () => {
    expect(leaving()).toBe(false);
    const { net } = begin();
    expect(leaving()).toBe(true);
    net.answer(analysing);
    await vi.advanceTimersByTimeAsync(0);
    expect(leaving()).toBe(false);
  });

  it("is stopped and forgotten when the person at the browser changes", async () => {
    const { net, uploads, seen } = begin();
    await runErasers();
    await vi.advanceTimersByTimeAsync(0);
    expect(net.sent[0]?.signal.aborted).toBe(true);
    expect(uploads.get()).toEqual({ is: "idle" });
    expect(seen.at(-1)).toBe("idle");
    expect(leaving()).toBe(false);
  });

  it("is not ended by the answer to an upload before it, which was stopped for another person", async () => {
    const { net, uploads } = begin();
    // The person at the browser changes, and the next upload begins before the end of the first
    // one has arrived: it begins in the moment the store is empty.
    let next = false;
    uploads.subscribe(() => {
      if (uploads.get().is !== "idle" || next) return;
      next = true;
      uploads.start(workspace, new File([new Uint8Array(10)], "next.zip"), open);
    });
    await runErasers();
    await vi.advanceTimersByTimeAsync(0);
    expect(net.sent).toHaveLength(2);
    expect(uploads.get()).toMatchObject({ is: "sending", name: "next.zip" });
  });

  it("tells whoever listens of every step, and nobody who has stopped listening", () => {
    const net = network();
    const uploads = new Uploads(net.send);
    const heard = vi.fn<() => void>();
    const stop = uploads.subscribe(heard);
    uploads.start(workspace, file, open);
    net.progress(1);
    expect(heard).toHaveBeenCalledTimes(2);
    stop();
    net.progress(2);
    expect(heard).toHaveBeenCalledTimes(2);
  });
});

describe("an upload that ends while nobody looks at its screen", () => {
  /** An upload that nobody listens to, as when the person has gone to another screen. */
  function unwatched() {
    const net = network();
    const uploads = new Uploads(net.send);
    uploads.start(workspace, file, open);
    return { net, uploads };
  }

  beforeEach(() => {
    vi.mocked(showToast).mockClear();
    open.mockClear();
  });

  it("says that the export is uploaded, with the way to the import", async () => {
    const { net } = unwatched();
    net.answer(analysing);
    await vi.advanceTimersByTimeAsync(0);
    expect(showToast).toHaveBeenCalledTimes(1);
    const [news] = vi.mocked(showToast).mock.calls[0] ?? [];
    expect(news).toMatchObject({ title: "“notes.zip” is uploaded", tone: "success" });
    expect(news?.action?.label).toBe("Open the import");
    news?.action?.onClick();
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("says that the upload broke off, and keeps saying it until it is read", async () => {
    const { net } = unwatched();
    net.fail(new TypeError("network error"));
    await vi.advanceTimersByTimeAsync(0);
    expect(vi.mocked(showToast).mock.calls[0]?.[0]).toMatchObject({
      title: "The upload of “notes.zip” broke off",
      description: "Nothing was imported. The import screen says more.",
      tone: "danger",
      timeout: 0,
    });
  });

  it("says that the server did not take the file", async () => {
    const { net } = unwatched();
    const body = { code: "quota_exceeded", message: "no room", field: null, made: null } as const;
    net.fail(new ApiError(413, "no room", body));
    await vi.advanceTimersByTimeAsync(0);
    expect(vi.mocked(showToast).mock.calls[0]?.[0]).toMatchObject({
      title: "The server did not take “notes.zip”",
      tone: "danger",
    });
  });

  it("says nothing of an upload that was stopped, which somebody did on purpose", async () => {
    const { uploads } = unwatched();
    uploads.stop();
    await vi.advanceTimersByTimeAsync(0);
    expect(uploads.get()).toMatchObject({ is: "ended", end: { why: "stopped" } });
    expect(showToast).not.toHaveBeenCalled();
  });

  it("says nothing while the screen of its workspace is open, which says it itself", async () => {
    const { net, uploads } = unwatched();
    const close = uploads.watch(workspace);
    net.fail(new TypeError("network error"));
    await vi.advanceTimersByTimeAsync(0);
    expect(showToast).not.toHaveBeenCalled();
    close();
  });

  it("says it while the import screen of another workspace is open, which shows nothing of it", async () => {
    const { net, uploads } = unwatched();
    // That screen listens too, to know that this tab is busy. It is not the upload's own.
    uploads.subscribe(() => undefined);
    uploads.watch(elsewhere);
    net.fail(new TypeError("network error"));
    await vi.advanceTimersByTimeAsync(0);
    expect(showToast).toHaveBeenCalledTimes(1);
  });

  it("says it again once its screen has been closed", async () => {
    const { net, uploads } = unwatched();
    uploads.watch(workspace)();
    net.fail(new TypeError("network error"));
    await vi.advanceTimersByTimeAsync(0);
    expect(showToast).toHaveBeenCalledTimes(1);
  });

  it("keeps what an upload left for the screen of its workspace, whatever another one reads", async () => {
    const { net, uploads } = unwatched();
    net.fail(new TypeError("network error"));
    await vi.advanceTimersByTimeAsync(0);
    uploads.clear(elsewhere);
    expect(uploads.get()).toMatchObject({ is: "ended", workspace });
    uploads.clear(workspace);
    expect(uploads.get()).toEqual({ is: "idle" });
  });
});

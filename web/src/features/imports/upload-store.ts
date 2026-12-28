import type { Import, WorkspaceId } from "@/api/types";
import { uploadImport } from "@/api/upload";
import { onErase } from "@/lib/erasers";
import { showToast, type ToastOptions } from "@/ui";

import { WINDOW_MS, type Sample } from "./numbers";

/**
 * The upload of an export, kept outside the screens: it goes on while the person looks at
 * something else in the app, and the import screen shows it again when they come back. One at a
 * time in a tab. Closing the window ends it, and nothing is imported then.
 */

/** How an upload ended without the server having the file. */
export type UploadEnd =
  /** The person stopped it. */
  | { why: "stopped" }
  /** The connection broke. */
  | { why: "broken" }
  /** The server answered that it does not take it. */
  | { why: "refused"; error: unknown };

/** What is sent, and how much of it has gone. */
interface Sent {
  workspace: WorkspaceId;
  name: string;
  size: number;
  sent: number;
}

export type UploadState =
  | { is: "idle" }
  /** `samples`: how far it was at moments of the last seconds, oldest first. */
  | ({ is: "sending"; samples: readonly Sample[] } & Sent)
  | ({ is: "ended"; end: UploadEnd } & Sent)
  /** The server has all of it and reads it now. The screen takes it from here. */
  | { is: "stored"; workspace: WorkspaceId; stored: Import };

type Send = typeof uploadImport;

const idle: UploadState = { is: "idle" };

function endOf(error: unknown): UploadEnd {
  if (error instanceof DOMException && error.name === "AbortError") return { why: "stopped" };
  // What `fetch` and the upload both say when no answer came at all.
  if (error instanceof TypeError) return { why: "broken" };
  return { why: "refused", error };
}

/** The samples to keep: those of the time the speed is measured over. */
function recent(samples: readonly Sample[], now: Sample): Sample[] {
  return [...samples.filter(({ at }) => at >= now.at - WINDOW_MS), now];
}

/** What ends the upload that runs: its own stop, and the tidying up after it. */
interface Running {
  stopper: AbortController;
  tidy: () => void;
  /** Leads to the screen of the import, from wherever the person is by then. */
  open: () => void;
}

/**
 * What is said about an upload that has ended, to somebody who is not looking at its screen: they
 * were told that they can go on working meanwhile, and nothing else would tell them. Nothing for
 * one that the person stopped, which they did on that screen.
 */
function newsOf(state: UploadState, name: string): ToastOptions | null {
  if (state.is === "stored") {
    return {
      title: `“${name}” is uploaded`,
      description: "Zettel is reading it now. Nothing is imported until you start it.",
      tone: "success",
    };
  }
  if (state.is !== "ended" || state.end.why === "stopped") return null;
  return {
    title:
      state.end.why === "broken"
        ? `The upload of “${name}” broke off`
        : `The server did not take “${name}”`,
    description: "Nothing was imported. The import screen says more.",
    tone: "danger",
    // It stays until it is read: it is the only word about a long upload that came to nothing.
    timeout: 0,
  };
}

export class Uploads {
  readonly #send: Send;
  readonly #listeners = new Set<() => void>();
  /** How many screens show the uploads of each workspace now. */
  readonly #shown = new Map<WorkspaceId, number>();
  #state = idle;
  #running: Running | null = null;

  constructor(send: Send = uploadImport) {
    this.#send = send;
  }

  readonly get = (): UploadState => this.#state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /**
   * The screen of a workspace's imports is open, until the result is called. It says how an
   * upload to that workspace ended, so nothing else has to.
   */
  readonly watch = (workspace: WorkspaceId): (() => void) => {
    this.#shown.set(workspace, (this.#shown.get(workspace) ?? 0) + 1);
    return () => {
      this.#shown.set(workspace, (this.#shown.get(workspace) ?? 1) - 1);
    };
  };

  #set(next: UploadState): void {
    this.#state = next;
    for (const listener of [...this.#listeners]) listener();
  }

  /** So many bytes have gone by now. Without news, the same as before. */
  #note(sent?: number): void {
    const state = this.#state;
    if (state.is !== "sending") return;
    const gone = sent ?? state.sent;
    this.#set({
      ...state,
      sent: gone,
      samples: recent(state.samples, { at: Date.now(), sent: gone }),
    });
  }

  /** Everything that runs beside an upload, and how to end it. */
  #begin(open: () => void): Running {
    const stopper = new AbortController();
    const ask = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", ask);
    // Also while nothing arrives, so that the screen can say that nothing does.
    const ticking = setInterval(() => this.#note(), 1000);
    const forget = onErase(() => {
      stopper.abort();
      running.tidy();
      this.#set(idle);
    });
    const running: Running = {
      stopper,
      open,
      tidy: () => {
        clearInterval(ticking);
        window.removeEventListener("beforeunload", ask);
        forget();
        if (this.#running === running) this.#running = null;
      },
    };
    return running;
  }

  /**
   * Sends an export, unless one is on its way. `open` leads to the screen of the import: it is
   * offered with the news of how the upload ended, when that screen is not the one on show.
   */
  start(workspace: WorkspaceId, file: File, open: () => void): void {
    if (this.#state.is === "sending") return;
    const running = this.#begin(open);
    this.#running = running;
    const sent: Sent = { workspace, name: file.name, size: file.size, sent: 0 };
    this.#set({ is: "sending", ...sent, samples: [{ at: Date.now(), sent: 0 }] });
    const watch = { progress: (gone: number) => this.#note(gone) };
    this.#send(workspace, file, watch, running.stopper.signal).then(
      (stored) => this.#ended(running, () => ({ is: "stored", workspace, stored })),
      (error: unknown) =>
        this.#ended(running, ({ name, size, sent: gone }) => ({
          is: "ended",
          workspace,
          name,
          size,
          sent: gone,
          end: endOf(error),
        })),
    );
  }

  /** The upload has its answer. One that was erased meanwhile is nobody's to read any more. */
  #ended(running: Running, next: (sending: Sent) => UploadState): void {
    const state = this.#state;
    if (this.#running !== running || state.is !== "sending") return;
    running.tidy();
    const ended = next(state);
    // The screen of its workspace says it itself. That of another workspace does not.
    const isShown = (this.#shown.get(state.workspace) ?? 0) > 0;
    const news = isShown ? null : newsOf(ended, state.name);
    this.#set(ended);
    if (news !== null) {
      showToast({ ...news, action: { label: "Open the import", onClick: running.open } });
    }
  }

  /** The person stops the upload that runs. */
  stop(): void {
    this.#running?.stopper.abort();
  }

  /**
   * What an upload to this workspace left is read: its screen starts from nothing again. What
   * one to another workspace left stays for the screen of that one.
   */
  clear(of: WorkspaceId | "any"): void {
    const state = this.#state;
    if (state.is === "idle" || state.is === "sending") return;
    if (of === "any" || state.workspace === of) this.#set(idle);
  }
}

/** The one upload of this tab. */
export const importUpload = new Uploads();

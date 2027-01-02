import { ApiError } from "@/api/errors";
import { request } from "@/api/request";
import type { ExportEnd, LastExport, WorkspaceId } from "@/api/types";
import { onErase } from "@/lib/erasers";
import { showToast } from "@/ui";

/** How long it is from one look to the next. */
const BETWEEN = 5_000;

/** How long nothing may run until nobody looks any more: an export can wait for its turn, and a server start anew. */
const QUIET = 120_000;

const reasons: Record<ExportEnd, string> = {
  not_taken:
    "The connection was closed, or too slow. If you did not stop the download yourself, try again on a faster line, or export a space or a page.",
  took_too_long: "An export may take twelve hours. Export a space or a page instead.",
  not_allowed: "You can no longer open what was left of it.",
  not_enough_memory:
    "The server had not enough memory for it. Try again later, or export a space or a page.",
  server_stopped: "The server was stopped. Try again in a moment.",
  server_fault: "Something went wrong on the server, and its log says what.",
};

function tell(why: ExportEnd): void {
  showToast({
    title: "The export did not arrive whole",
    description: `${reasons[why]} What was downloaded cannot be opened.`,
    tone: "danger",
    timeout: 0,
  });
}

/** What is known of the exports of this person from one look to the next. */
export class ExportNews {
  /** When the export began whose end is known: that one is no news. */
  #known: string | null = null;
  #isRunning = false;

  constructor(before: LastExport) {
    this.hear(before);
  }

  get isRunning(): boolean {
    return this.#isRunning;
  }

  /** Why an export broke off that has done so since the last time. */
  hear(last: LastExport): ExportEnd | null {
    const wasRunning = this.#isRunning;
    this.#isRunning = last.state === "running";
    switch (last.state) {
      case "running":
        return null;
      case "never":
        // A server that starts anew knows of none, and no export outlives its server.
        return wasRunning ? "server_stopped" : null;
      case "whole":
      case "broke_off": {
        const isNews = last.began_at !== this.#known;
        this.#known = last.began_at;
        return isNews && last.state === "broke_off" ? last.why : null;
      }
    }
  }
}

/** Whoever looks at the moment, with the time until which they do. */
interface Watch {
  until: number;
  ended: AbortSignal;
}

const watches = new Map<WorkspaceId, Watch>();

const look = (workspace_id: WorkspaceId, signal: AbortSignal) =>
  request("GET /api/workspaces/{workspace_id}/export/state", { path: { workspace_id } }, signal);

/** What the server says, or `null` if it says nothing now. Fails for somebody who may not ask any more. */
async function looked(workspace: WorkspaceId, signal: AbortSignal): Promise<LastExport | null> {
  try {
    return await look(workspace, signal);
  } catch (error) {
    const isOut =
      error instanceof ApiError && (error.code === "unauthenticated" || error.code === "not_found");
    if (isOut) throw error;
    return null;
  }
}

const pause = () => new Promise((resolve) => setTimeout(resolve, BETWEEN));

async function follow(workspace: WorkspaceId, watch: Watch): Promise<void> {
  // Nobody knows what was so before until the server has answered once: the first answer is no news, whenever it comes.
  const first = await looked(workspace, watch.ended);
  let news = first === null ? null : new ExportNews(first);
  while (Date.now() < watch.until) {
    await pause();
    if (watch.ended.aborted) return;
    const last = await looked(workspace, watch.ended);
    if (last === null) continue;
    const why = news?.hear(last) ?? null;
    news ??= new ExportNews(last);
    if (why !== null) tell(why);
    if (news.isRunning) watch.until = Date.now() + QUIET;
  }
}

/**
 * Says so if an export breaks off that the browser is downloading from now on. The browser says only that a download
 * failed, and tells the page nothing of it, so this asks the server now and then, for as long as one runs.
 */
export async function watchExports(workspace: WorkspaceId): Promise<void> {
  const until = Date.now() + QUIET;
  const running = watches.get(workspace);
  if (running !== undefined) {
    running.until = until;
    return;
  }
  const end = new AbortController();
  const watch = { until, ended: end.signal };
  watches.set(workspace, watch);
  const keep = onErase(() => end.abort());
  try {
    await follow(workspace, watch);
  } catch {
    // Somebody who is signed out, or no member any more, is told so elsewhere.
  } finally {
    keep();
    watches.delete(workspace);
  }
}

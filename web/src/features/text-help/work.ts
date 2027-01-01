import { ApiError, errorCode } from "@/api/errors";
import { request } from "@/api/request";
import type {
  AiDestination,
  AiStanding,
  NewTextHelp,
  PageId,
  TextHelpId,
  TextHelpNow,
  WorkspaceId,
} from "@/api/types";
import type { HelpStanding, HelpText, Suggestion, Wish } from "@/editor";
import { hostOf, whose } from "@/features/ai-settings";
import { endWords, failureWords, refusalWords } from "@/features/assistant";

/** What of help with the text is loaded when somebody first needs it. */

const HELP = "/api/workspaces/{workspace_id}/pages/{page_id}/text-help";
const ONE = `${HELP}/{help_id}` as const;

/** Before the next state is asked for. The server waits for news, so this is for one that has some at once. */
const SOON_MS = 30;
/** Between two tries when the server does not answer, and how many there are. */
const LATER_MS = 3000;
const TRIES = 10;

const LOST = "The server does not have this suggestion any more. Try again.";
const AWAY = "The server cannot be reached. Try again.";

export function asksFor({
  destination,
  model,
}: Extract<AiStanding, { state: "on" }>): HelpStanding {
  return { is: "asks", host: hostOf(destination), model, whose: whose(destination) };
}

/** Gives back why it was not stored, or `null`. */
export async function agreeTo(
  workspace_id: WorkspaceId,
  destination: AiDestination,
): Promise<string | null> {
  try {
    await request("PUT /api/workspaces/{workspace_id}/assistant/agreement", {
      path: { workspace_id },
      body: { origin: destination.origin },
    });
    return null;
  } catch (error) {
    return errorCode(error) === "conflict"
      ? "The text goes to another address by now. Look at it, then decide."
      : refusalWords(error);
  }
}

const bodyOf = (wish: Wish, text: HelpText): NewTextHelp => ({
  blocks: [],
  before: [],
  ...wish,
  ...text,
});

function endOf({ state, blocks }: TextHelpNow): Suggestion {
  const ended = (why: string): Suggestion => ({ is: "ended", blocks, why });
  switch (state.state) {
    case "running":
      return { is: "writing", blocks };
    case "done":
      return blocks.length === 0
        ? ended("The language model said nothing.")
        : { is: "whole", blocks };
    case "stopped":
      return ended("Stopped.");
    case "cut_off":
      return ended("This got too long, and ends here.");
    case "declined":
      return ended("The language model would not do this.");
    case "over_limit":
      return ended(endWords(state) ?? "");
    case "failed":
      return ended(
        state.why === "too_long"
          ? "This is more than the language model can read at once. Mark less of it."
          : failureWords(state.why),
      );
  }
}

const later = (ms: number, signal: AbortSignal): Promise<void> =>
  new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    signal.addEventListener("abort", () => {
      clearTimeout(timer);
      resolve();
    });
  });

/** The server has answered, and will not say anything else. */
const isRefusal = (error: unknown): boolean =>
  error instanceof ApiError && error.status >= 400 && error.status < 500 && error.status !== 429;

/** One suggestion, from the press that asked for it to its end. */
export class Asking {
  readonly #path: { workspace_id: WorkspaceId; page_id: PageId };
  readonly #tell: (now: Suggestion) => void;
  readonly #signal: AbortSignal;
  #id: TextHelpId | null = null;
  #isStopped = false;
  #isAskedAgain = false;
  #isOver = false;

  constructor(
    path: { workspace_id: WorkspaceId; page_id: PageId },
    tell: (now: Suggestion) => void,
    signal: AbortSignal,
  ) {
    this.#path = path;
    this.#tell = tell;
    this.#signal = signal;
  }

  async run(wish: Wish, text: HelpText): Promise<void> {
    try {
      const begun = await request(`POST ${HELP}`, { path: this.#path, body: bodyOf(wish, text) });
      this.#id = begun.id;
      if (this.#isStopped) await this.#sendStop(begun.id);
      if (!this.#signal.aborted) await this.#follow(begun);
    } catch (error) {
      this.#tell({ is: "ended", blocks: [], why: refusalWords(error) });
    }
    // One that nobody reads any more goes on until it is stopped.
    this.#isOver = !this.#signal.aborted;
  }

  /** Reads along to the end. Each answer has all of the text so far. */
  async #follow(begun: TextHelpNow): Promise<void> {
    let now = begun;
    let failures = 0;
    while (now.state.state === "running" && !this.#signal.aborted) {
      try {
        const path = { ...this.#path, help_id: now.id };
        now = await request(`GET ${ONE}`, { path, query: { seen: now.revision } }, this.#signal);
        failures = 0;
        this.#tell(endOf(now));
        await later(SOON_MS, this.#signal);
      } catch (error) {
        failures += 1;
        const isGone = isRefusal(error);
        if (isGone || failures >= TRIES) {
          this.#tell({ is: "ended", blocks: now.blocks, why: isGone ? LOST : AWAY });
          return;
        }
        await later(LATER_MS, this.#signal);
      }
    }
  }

  /**
   * Nothing more is written for it. What there is comes with the next answer. A request that does not get there is none:
   * it can be asked for again, and what is asked for while one is on its way goes out if that one fails.
   */
  stop(): void {
    if (this.#isOver) return;
    if (this.#isStopped) {
      this.#isAskedAgain = true;
      return;
    }
    this.#isStopped = true;
    if (this.#id !== null) void this.#sendStop(this.#id);
  }

  async #sendStop(help_id: TextHelpId): Promise<void> {
    try {
      await request(`POST ${ONE}/stop`, { path: { ...this.#path, help_id } });
    } catch (error) {
      // It has ended, or the server does not have it any more.
      if (isRefusal(error)) return;
      this.#isStopped = false;
      const isAskedAgain = this.#isAskedAgain;
      this.#isAskedAgain = false;
      if (isAskedAgain) this.stop();
    }
  }
}

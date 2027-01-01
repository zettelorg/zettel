import { type QueryClient, QueryObserver } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { AiStanding, PageId, WorkspaceId } from "@/api/types";
import type { HelpStanding, HelpText, Running, Suggestion, TextHelp, Wish } from "@/editor";
import { fetched } from "@/lib/fetched-code";

const work = fetched(() => import("./work"));

const OFF: HelpStanding = { is: "off" };
const READY: HelpStanding = { is: "ready" };

/**
 * Whoever helps with the text of one page: the language model of the workspace, by the same rules as
 * the assistant. **Nothing is asked of anybody before somebody marks text or opens the menu of
 * blocks**, and then only this server how it stands. A text goes out with a press alone (`ask`).
 */
export class Helper implements TextHelp {
  readonly #client: QueryClient;
  readonly #path: { workspace_id: WorkspaceId; page_id: PageId };
  readonly #listeners = new Set<() => void>();
  #standing: HelpStanding = OFF;
  #known: AiStanding | undefined;
  #unfollow: (() => void) | null = null;
  #again: (() => void) | null = null;

  constructor(client: QueryClient, workspace_id: WorkspaceId, page_id: PageId) {
    this.#client = client;
    this.#path = { workspace_id, page_id };
  }

  standing = (): HelpStanding => this.#standing;

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  want = (): void => {
    // What could not be had the last time is asked for once more.
    if (this.#again !== null) {
      this.#again();
      return;
    }
    const { workspace_id } = this.#path;
    const observer = new QueryObserver(this.#client, {
      queryKey: keys.assistant(workspace_id),
      queryFn: ({ signal }) =>
        request("GET /api/workspaces/{workspace_id}/assistant", { path: { workspace_id } }, signal),
      // Without an answer there is no help, and nobody has asked for any.
      meta: { handles: "all" },
    });
    const unfollow = observer.subscribe(({ data }) => void this.#hear(data));
    const again = () => {
      const { data, isError } = observer.getCurrentResult();
      if (isError) void observer.refetch();
      void this.#hear(data);
    };
    window.addEventListener("online", again);
    this.#again = again;
    this.#unfollow = () => {
      unfollow();
      window.removeEventListener("online", again);
    };
    void this.#hear(observer.getCurrentResult().data);
  };

  async #hear(known: AiStanding | undefined): Promise<void> {
    if (known === undefined || known === this.#known) return;
    this.#known = known;
    if (known.state === "off") this.#tell(OFF);
    else if (known.agreement.state === "given") this.#tell(READY);
    else await this.#say(known);
  }

  /** What somebody has to agree to, in words that are fetched then. */
  async #say(known: Extract<AiStanding, { state: "on" }>): Promise<void> {
    const code = await work().catch(() => null);
    if (this.#known !== known) return;
    if (code !== null) this.#tell(code.asksFor(known));
    // Nothing is known then, so that the next time begins anew.
    else this.#known = undefined;
  }

  #tell(standing: HelpStanding): void {
    this.#standing = standing;
    for (const listener of [...this.#listeners]) listener();
  }

  agree = async (): Promise<string | null> => {
    const known = this.#known;
    if (known?.state !== "on") return null;
    const { workspace_id } = this.#path;
    const problem = await (await work()).agreeTo(workspace_id, known.destination);
    // The server has it. Whoever waits for how it stands now could wait for as long as they are offline.
    if (problem === null) this.#tell(READY);
    void this.#client.invalidateQueries({ queryKey: keys.assistant(workspace_id) });
    return problem;
  };

  ask = (wish: Wish, text: HelpText, hear: (now: Suggestion) => void): Running => {
    const ends = new AbortController();
    const tell = (now: Suggestion) => {
      if (!ends.signal.aborted) hear(now);
    };
    const begun = work().then(
      ({ Asking }) => {
        const asking = new Asking(this.#path, tell, ends.signal);
        void asking.run(wish, text).then(() => {
          // What it was refused for can be that the assistant is another one by now.
          void this.#client.invalidateQueries({
            queryKey: keys.assistant(this.#path.workspace_id),
          });
        });
        return asking;
      },
      () => {
        tell({ is: "ended", blocks: [], why: "This could not be loaded. Try again in a moment." });
        return null;
      },
    );
    return {
      stop: () => void begun.then((asking) => asking?.stop()),
      leave: () => {
        ends.abort();
        void begun.then((asking) => asking?.stop());
      },
    };
  };

  /** The page is not shown any more. */
  end(): void {
    this.#unfollow?.();
    this.#unfollow = null;
    this.#again = null;
  }
}

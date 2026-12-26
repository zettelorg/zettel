import { TitleSearch } from "./client";
import type { FromWorker, IndexPort } from "./protocol";

export {
  TitleSearch,
  type IndexState,
  type IndexStatus,
  type TitleAnswer,
  type Titled,
} from "./client";
export type { FromWorker, IndexPort, TitleHit, ToWorker, VisitInput } from "./protocol";

/** A worker of this browser with the compiled matcher. It throws where there are no workers. */
function workerPort<Id>(): IndexPort<Id> {
  const worker = new Worker(new URL("./worker.ts", import.meta.url), {
    type: "module",
    name: "titles",
  });
  return {
    post: (message) => {
      worker.postMessage(message);
    },
    listen: (on, failed) => {
      worker.addEventListener("message", ({ data }: MessageEvent<FromWorker<Id>>) => {
        on(data);
      });
      // A file that does not load, or an error nothing caught.
      worker.addEventListener("error", failed);
      worker.addEventListener("messageerror", failed);
    },
    close: () => {
      worker.terminate();
    },
  };
}

/**
 * The titles of one workspace, searched off the page's thread: `const titles = openTitleIndex<PageId>()`.
 * Nothing is loaded before this is called, so call it after the first paint.
 */
export function openTitleIndex<Id extends string>(): TitleSearch<Id> {
  return new TitleSearch<Id>(workerPort);
}

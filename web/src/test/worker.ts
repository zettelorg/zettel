import type { FromWorker, Port } from "@/ui/shown/worker/port";
import type { Work } from "@/ui/shown/worker/serve";

/**
 * In the place of a worker, which a test has none of: the code of the worker itself, in the thread
 * of the test. `work` fetches what the worker does with a piece of work.
 */
export function standIn<Wanted, Done>(
  work: () => Promise<Work<Wanted, Done>>,
): () => Port<Wanted, Done> {
  return () => {
    let hear: ((said: FromWorker<Done>) => void) | null = null;
    let isOpen = true;
    const say = (said: FromWorker<Done>) => {
      if (isOpen) hear?.(said);
    };
    return {
      post: (message) => {
        if (message.is === "ping") {
          queueMicrotask(() => say({ is: "here" }));
          return;
        }
        void work().then(async (does) => {
          say({ is: "begun" });
          say({ is: "done", done: await does(message.wanted) });
        });
      },
      listen: (on) => {
        hear = on;
      },
      close: () => {
        isOpen = false;
      },
    };
  };
}

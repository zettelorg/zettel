/**
 * What a page and a worker of its own say to each other, whatever the work is: drawing a diagram,
 * reading code. The page gives one piece of work at a time and gets what came of it.
 */

export type ToWorker<Wanted> =
  | { is: "work"; wanted: Wanted }
  /** Asks whether the worker is there. One that is busy with its work does not answer. */
  | { is: "ping" };

export type FromWorker<Done> =
  /** It has the work now. Until then its own file may still be on its way. */
  { is: "begun" } | { is: "here" } | { is: "done"; done: Done };

/** A worker as the page has it. A test has one of its own making. */
export interface Port<Wanted, Done> {
  post: (message: ToWorker<Wanted>) => void;
  /** `failed`: its file did not load, or an error that nothing caught. */
  listen: (on: (said: FromWorker<Done>) => void, failed: () => void) => void;
  /** Ends it, whatever it is doing. */
  close: () => void;
}

/** A worker of this browser as such a port. */
export function portOf<Wanted, Done>(worker: Worker): Port<Wanted, Done> {
  return {
    post: (message) => {
      worker.postMessage(message);
    },
    listen: (on, failed) => {
      worker.addEventListener("message", ({ data }: MessageEvent<FromWorker<Done>>) => {
        on(data);
      });
      worker.addEventListener("error", failed);
      worker.addEventListener("messageerror", failed);
    },
    close: () => {
      worker.terminate();
    },
  };
}

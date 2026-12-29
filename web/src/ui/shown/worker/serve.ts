import type { FromWorker, ToWorker } from "./port";

/** What a worker does with a piece of work. It never fails: it answers with whatever says so. */
export type Work<Wanted, Done> = (wanted: Wanted) => Done | Promise<Done>;

/**
 * The worker's side of `turns.ts`, for every worker that the page gives work in turns. It says
 * `begun` when it has a piece of work and `done` with what came of it. While `work` keeps this
 * thread it answers nothing, which is how the page knows.
 */
export function serve<Wanted, Done>(work: Work<Wanted, Done>): void {
  const say = (said: FromWorker<Done>) => {
    self.postMessage(said);
  };
  self.addEventListener("message", ({ data }: MessageEvent<ToWorker<Wanted>>) => {
    if (data.is === "ping") {
      say({ is: "here" });
      return;
    }
    say({ is: "begun" });
    void Promise.resolve(data.wanted)
      .then(work)
      .then((done) => {
        say({ is: "done", done });
      });
  });
}

import type { Answer, Wanted } from "@/ui/shown/code/protocol";
import type { FromWorker, Port, ToWorker } from "@/ui/shown/worker/port";

/**
 * A worker that reads code as a test holds it: it says what the test has it say, and nothing by
 * itself. A test takes it in the place of the real one with
 * `vi.mock("@/ui/shown/code/spawn", () => import("@/test/held-reader"))`.
 */
export class Held {
  /** What it was given, in its order. */
  readonly given: ToWorker<Wanted>[] = [];
  isClosed = false;
  say: (said: FromWorker<Answer>) => void = () => undefined;
  breaks: () => void = () => undefined;
}

/** Every worker that was started, in the order in which they were. */
export const held: Held[] = [];

/** The one that was started last. */
export function latest(): Held {
  const worker = held.at(-1);
  if (!worker) throw new Error("No worker was started");
  return worker;
}

export function spawn(): Port<Wanted, Answer> {
  const worker = new Held();
  held.push(worker);
  return {
    post: (message) => {
      worker.given.push(message);
    },
    listen: (on, failed) => {
      worker.say = on;
      worker.breaks = failed;
    },
    close: () => {
      worker.isClosed = true;
    },
  };
}

import { type Port, portOf } from "../worker/port";

import type { Answer, Wanted } from "./protocol";

/**
 * A worker of this browser with the library that draws. This is the one place that starts it. It
 * throws where there are no workers.
 */
export const spawn = (): Port<Wanted, Answer> =>
  portOf(new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name: "diagrams" }));

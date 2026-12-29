import { standIn } from "./worker";

/** In the place of the worker that reads code for a text that is only read. Every test has it (`setup.ts`). */
export const spawn = standIn(async () => (await import("@/ui/shown/code/answer")).answer);

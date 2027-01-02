import { standIn } from "./worker";

/** In the place of the worker that reads formulas. Every test has it (`setup.ts`). */
export const spawn = standIn(async () => (await import("@/ui/shown/formula/answer")).answer);

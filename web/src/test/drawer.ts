import { standIn } from "./worker";

/** In the place of the worker that draws diagrams. Every test has it (`setup.ts`). */
export const spawn = standIn(async () => (await import("@/ui/shown/diagram/answer")).answer);

/**
 * What draws a diagram from its source, for every place that shows one: the editor, and a text that
 * is only read (an older version, the page of a public link). There is no second way to draw one.
 *
 * It is not part of `@/ui`, which every page loads first. Import it only from a file that is fetched
 * when a text has a diagram, so that a page without one never asks for it.
 */
export { addressOf, draw, type Drawing } from "./draw";
export { inert } from "./inert";
export { mistakeOf, type Mistake } from "./library";
export { Picture } from "./Picture";
export { useDrawing } from "./useDrawing";

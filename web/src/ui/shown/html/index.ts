/**
 * What shows the HTML that somebody wrote, for every place that shows it: the editor, and a text that
 * is only read (an older version, the page of a public link). There is no second way to show it: the
 * frame is the one of `frame.ts`, and the source is handed to it there.
 *
 * It is not part of `@/ui`, which every page loads first. Import it only from a file that is fetched
 * when a text has such a block, so that a page without one never asks for it.
 */
export { FRAME_TITLE } from "./frame";
export { HtmlIcon } from "./icon";
export { follow, HTML_HEIGHT, MOST_BY_ITSELF, type Own, UNKNOWN, within } from "./height";
export { Says } from "./Says";
export { Stage } from "./Stage";
export { useFrame } from "./useFrame";
export { HAS_SCRIPTS, LOST, WAY_IN, WAY_OUT } from "./words";

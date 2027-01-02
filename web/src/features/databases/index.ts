/**
 * Databases: a page whose subpages are its rows, shown as a table, a board or a calendar. Whoever imports this has all of its
 * code, so only what is fetched when somebody opens the first database does (`features/page/database-parts.ts`).
 */
export type { InText } from "./context";
export { DatabaseView, type Beside, type DatabaseViewProps, type OpenRow } from "./database-view";
export { isUndoKey } from "./in-view";
export { TextHead } from "./text-head";

import { sayPlace, type PagePlace } from "./place";
import type { NewDatabase, PageTitle } from "./types";

/**
 * A new database, as a request says it. It begins with one column that most lists of things want, and with its options, so
 * that somebody who has never made one sees at once what a column is for.
 */
export const sayNewDatabase = (place: PagePlace, title: PageTitle): NewDatabase => ({
  ...sayPlace(place),
  title,
  columns: [{ name: "Status", kind: "select", options: ["To do", "Doing", "Done"] }],
});

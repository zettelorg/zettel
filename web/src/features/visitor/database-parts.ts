import { fetchedLater } from "@/features/blocks";

/**
 * What draws the rows of a database and the values of a row. It is a file of its own, which a page with neither never asks for.
 * If it does not come, the rows are the list of pages that they are anywhere else.
 */
export const useDatabaseParts = fetchedLater(() => import("./shown-database"));

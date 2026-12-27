import { lazy } from "react";

/**
 * The page of one tag, as a chunk of its own: the row of tags on a page is loaded with every
 * page, and must not bring this screen along.
 */
export const TagPage = lazy(async () => ({ default: (await import("./TagPage")).TagPage }));

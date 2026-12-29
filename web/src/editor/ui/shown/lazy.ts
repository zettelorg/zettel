import { type Lazy, lazily } from "../lazy";
import type * as Parts from "./shownParts";

/**
 * What shows HTML and diagrams, and links as previews or players. It is a file of its own, which a
 * page without such a block never asks for. The source is code like any other, and is typed in
 * without it; a link is a link without it.
 */
export type ShownParts = typeof Parts;

export type LoadShown = () => Promise<ShownParts>;

export type LazyShown = Lazy<ShownParts>;

/** What every page fetches unless it is told another way. A browser fetches the file once. */
export const sharedShown: LazyShown = lazily(() => import("./shownParts"));

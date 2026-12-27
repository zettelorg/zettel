import { type Lazy, lazily } from "../lazy";
import type * as Parts from "./handleParts";

/**
 * What draws the handle beside a block, follows the pointer to put it there, and drags blocks by
 * it. It is a file of its own: nothing that a key, a paste or a drop does needs it.
 */
export type HandleParts = typeof Parts;

export type LoadHandle = () => Promise<HandleParts>;

/** These parts as far as they are fetched, for everything that has to work before they are. */
export type LazyHandle = Lazy<HandleParts>;

/** What every page fetches unless it is told another way. A browser fetches the file once. */
export const sharedHandle: LazyHandle = lazily(() => import("./handleParts"));

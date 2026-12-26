import { type Lazy, lazily } from "../lazy";
import type * as Parts from "./formatParts";

/**
 * What draws the bar over marked text, the link editor and the entries of a block's menu. It is a
 * file of its own: the marks, their keys and the link that is being written work without it.
 */
export type FormatParts = typeof Parts;

export type LoadFormat = () => Promise<FormatParts>;

/** These parts as far as they are fetched, for everything that has to work before they are. */
export type LazyFormat = Lazy<FormatParts>;

export const lazyFormat = (load: LoadFormat): LazyFormat => lazily(load);

/** What every page fetches unless it is told another way. A browser fetches the file once. */
export const sharedFormat = lazyFormat(() => import("./formatParts"));

import { type Lazy, lazily } from "../lazy";
import type * as Parts from "./helpParts";

/**
 * What draws help with the text and puts a suggestion on the page. It is a file of its own, which a
 * page fetches when somebody first asks for help.
 */
export type HelpParts = typeof Parts;

export type LoadHelp = () => Promise<HelpParts>;

export type LazyHelp = Lazy<HelpParts>;

/** What every page fetches unless it is told another way. A browser fetches the file once. */
export const sharedHelp: LazyHelp = lazily(() => import("./helpParts"));

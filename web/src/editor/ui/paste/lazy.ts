import { type Lazy, lazily } from "../lazy";
import type * as Parts from "./clean";

/**
 * What says the HTML of other programs in the words of our blocks. It is a file of its own, which a
 * page fetches when it has nothing else to do, and at the latest when somebody pastes.
 */
export type CleanParts = typeof Parts;

export type LoadCleaning = () => Promise<CleanParts>;

/** The cleaning as far as it is fetched, for a paste that comes before it. */
export type LazyCleaning = Lazy<CleanParts>;

export const lazyCleaning = (load: LoadCleaning): LazyCleaning => lazily(load);

/** What every page fetches unless it is told another way. A browser fetches the file once. */
export const sharedCleaning = lazyCleaning(() => import("./clean"));

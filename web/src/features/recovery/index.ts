import { lazy } from "react";

/**
 * What stands under a page whose text is damaged: the last version that can be read, and the way
 * back to it. It is a chunk of its own, which nobody loads who never meets such a page.
 */
export const Recovery = lazy(async () => ({ default: (await import("./Recovery")).Recovery }));

declare const __ZETTEL_BUILD__: string;

/**
 * Which build of the UI this is: a hash of its sources, written in by `vite.config.ts`. What one
 * build saved in the browser, another does not read back.
 */
export const BUILD: string = __ZETTEL_BUILD__;

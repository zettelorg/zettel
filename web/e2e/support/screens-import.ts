import type { Screen } from "./screen.ts";

const IMPORT = "/w/$slug/settings/import";

/**
 * The import of a Trilium export. Its other steps need an export that the server has read: they
 * are looked at in `import.spec.ts`, which hands one over.
 */
export const importScreens: readonly Screen[] = [
  { route: IMPORT },
  { route: IMPORT, name: "as a guest", who: "guest" },
];

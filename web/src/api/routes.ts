import type { Health, Info } from "./types";

/**
 * What each `GET` route the UI reads answers with. `getJson` accepts only these paths, so a
 * component cannot make up a response type of its own.
 *
 * One line per route, naming a type from `./types` (or an array of one). `tooling/routes.test.ts` compares
 * every line with `api/openapi.json`.
 */
export interface GetRoutes {
  "/api/health": Health;
  "/api/info": Info;
}

export type GetPath = keyof GetRoutes;

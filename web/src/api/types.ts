/**
 * Every type that crosses the HTTP boundary, and what each route takes (`ApiRoutes`), re-exported
 * from the files `mise run gen` makes out of the Rust code.
 *
 * This barrel is the only module allowed to import from `./generated/` (an
 * eslint rule enforces it), and `types.test.ts` fails if a generated type is
 * missing here. Never declare a type for API JSON by hand: change the Rust type
 * and regenerate. The barrel lives outside `generated/` because the generator
 * owns that directory and deletes anything it did not write.
 */
export type { ApiErrorBody } from "./generated/ApiErrorBody";
export type { ApiErrorCode } from "./generated/ApiErrorCode";
export type { ApiRoutes } from "./generated/ApiRoutes";
export type { Health } from "./generated/Health";
export type { HealthStatus } from "./generated/HealthStatus";
export type { Info } from "./generated/Info";
export type { Item } from "./generated/Item";
export type { ItemId } from "./generated/ItemId";
export type { ItemName } from "./generated/ItemName";
export type { NewItem } from "./generated/NewItem";

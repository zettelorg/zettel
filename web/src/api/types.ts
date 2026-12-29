/**
 * Every type that crosses the HTTP boundary, and what each route takes (`ApiRoutes`), re-exported
 * from the files `mise run gen` makes out of the Rust code.
 *
 * The UI imports wire types from this module only. Its parts in `./wire/` hold the names, each in
 * the part that its first letter says, and are the only modules allowed to import from
 * `./generated/` (an eslint rule enforces both), and `types.test.ts` fails if a generated type is
 * missing there. Never declare a type for API JSON by hand: change the Rust type and regenerate.
 * The parts live outside `generated/` because the generator owns that directory and deletes
 * anything it did not write.
 */
export * from "./wire/a-h";
export * from "./wire/i-o";
export * from "./wire/p-r";
export * from "./wire/s-z";

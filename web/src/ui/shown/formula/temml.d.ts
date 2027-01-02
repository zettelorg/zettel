/** What the library knows, for the test that draws all of it (`library.test.ts`). */
declare module "temml/src/functions.js" {
  interface Command {
    numArgs: number;
    numOptionalArgs: number;
    argTypes?: readonly (string | null)[];
    infix: boolean;
  }
  const functions: Record<string, Command>;
  export default functions;
}
declare module "temml/src/defineEnvironment.js" {
  export const _environments: Record<string, unknown>;
}
declare module "temml/src/defineMacro.js" {
  export const _macros: Record<string, unknown>;
}
declare module "temml/src/symbols.js" {
  const symbols: Record<"math" | "text", Record<string, unknown>>;
  export default symbols;
}

/** The source of the library, of which only the file that it builds has types. */
declare module "temml/temml.js" {
  export { default } from "temml";
}

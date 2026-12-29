/**
 * The rules that every package of TypeScript in this repository is linted by, on top of the presets
 * `strictTypeChecked` and `stylisticTypeChecked`. `web/` and `desktop/` both read them here, so there
 * is one copy. This file imports nothing: each package brings its own plugins.
 * @type {import("eslint").Linter.RulesRecord}
 */
export const strictRules = {
  // Only `as const`. Narrow with a check, or give the value its type where it is made.
  "@typescript-eslint/consistent-type-assertions": ["error", { assertionStyle: "never" }],
  "@typescript-eslint/consistent-type-imports": [
    "error",
    { prefer: "type-imports", fixStyle: "inline-type-imports" },
  ],
  "@typescript-eslint/no-unused-vars": [
    "error",
    { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
  ],
  // Every member of a union gets a case, and `default` is refused where it could hide a new one.
  "@typescript-eslint/switch-exhaustiveness-check": [
    "error",
    {
      allowDefaultCaseForExhaustiveSwitch: false,
      considerDefaultExhaustiveForUnions: false,
      requireDefaultForNonUnion: true,
    },
  ],
  // `onClick={() => setOpen(true)}` is how handlers are written.
  "@typescript-eslint/no-confusing-void-expression": ["error", { ignoreArrowShorthand: true }],
  // A number prints as itself. Objects, `null` and `undefined` stay forbidden.
  "@typescript-eslint/restrict-template-expressions": ["error", { allowNumber: true }],
  complexity: ["error", 15],
  "max-depth": ["error", 4],
  eqeqeq: ["error", "always", { null: "ignore" }],
};

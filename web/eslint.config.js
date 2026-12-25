import js from "@eslint/js";
import { defineConfig } from "eslint/config";
import jsxA11y from "eslint-plugin-jsx-a11y-x";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

/** The one module that may assert a type. It turns untyped input into wire types. */
const BOUNDARY = "src/api/boundary.ts";

const USE_API_CLIENT = "Talk to the server through src/api/client.ts only.";
const networkGlobals = ["fetch", "XMLHttpRequest", "WebSocket", "EventSource"];

/**
 * Type-aware flat config: the project service type-checks each file through the tsconfig that
 * includes it. `tooling/eslint.test.ts` shows each rule named here failing on a bad example.
 *
 * File length is not limited here. `cargo xtask ratchet lines` caps it for every file, counting
 * physical lines; a second limit with its own way of counting could only disagree with it.
 * `complexity` stays: it counts paths (cyclomatic) where `ratchet complexity` measures how hard
 * they are to follow (cognitive).
 */
export default defineConfig(
  {
    ignores: ["dist/**", "coverage/**", "node_modules/**", "src/api/generated/**"],
  },
  js.configs.recommended,
  tseslint.configs.strictTypeChecked,
  tseslint.configs.stylisticTypeChecked,
  {
    languageOptions: {
      ecmaVersion: 2023,
      sourceType: "module",
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    rules: {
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
      // `onClick={() => setOpen(true)}` is how React handlers are written.
      "@typescript-eslint/no-confusing-void-expression": ["error", { ignoreArrowShorthand: true }],
      // A number prints as itself. Objects, `null` and `undefined` stay forbidden.
      "@typescript-eslint/restrict-template-expressions": ["error", { allowNumber: true }],
      complexity: ["error", 15],
      "max-depth": ["error", 4],
      eqeqeq: ["error", "always", { null: "ignore" }],
    },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    extends: [reactHooks.configs.flat.recommended, jsxA11y.configs.strict],
    languageOptions: { globals: globals.browser },
    rules: {
      // Wire types come from one place: the ts-rs barrel. See src/api/types.ts.
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              group: ["**/api/generated/*", "./generated/*"],
              message: "Import API types from src/api/types.ts, not from generated/ directly.",
            },
          ],
        },
      ],
      "no-restricted-globals": [
        "error",
        ...networkGlobals.map((name) => ({ name, message: USE_API_CLIENT })),
      ],
      "no-restricted-properties": [
        "error",
        ...["window", "globalThis", "self"].flatMap((object) =>
          networkGlobals.map((property) => ({ object, property, message: USE_API_CLIENT })),
        ),
        { object: "navigator", property: "sendBeacon", message: USE_API_CLIENT },
      ],
    },
  },
  {
    files: ["src/api/**/*.ts"],
    rules: { "no-restricted-globals": "off" },
  },
  {
    // The barrel is the one module that re-exports the generated files.
    files: ["src/api/types.ts"],
    rules: { "no-restricted-imports": "off" },
  },
  {
    files: [BOUNDARY],
    rules: {
      "@typescript-eslint/consistent-type-assertions": [
        "error",
        { assertionStyle: "as", objectLiteralTypeAssertions: "never" },
      ],
    },
  },
  {
    files: ["*.config.{js,ts}", "tooling/**/*.ts"],
    languageOptions: { globals: globals.node },
  },
);

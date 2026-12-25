import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

/**
 * Flat config, parser-only (no `projectService`): `tsc -b` already type-checks
 * everything, so type-aware rules would only duplicate it.
 *
 * The size/shape rules (`complexity`, `max-lines`, `max-depth`) are the
 * per-function / per-file guard rails; the repo-wide 1000-line cap lives in
 * `cargo xtask ratchet lines`.
 */
export default tseslint.config(
  {
    ignores: ["dist/**", "coverage/**", "node_modules/**", "src/api/generated/**"],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["**/*.{ts,tsx}"],
    languageOptions: {
      ecmaVersion: 2023,
      sourceType: "module",
      globals: { ...globals.browser },
    },
    plugins: {
      "react-hooks": reactHooks,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/consistent-type-imports": [
        "error",
        { prefer: "type-imports", fixStyle: "inline-type-imports" },
      ],
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
      ],
      complexity: ["error", 15],
      "max-lines": ["error", { max: 400, skipBlankLines: true, skipComments: true }],
      "max-depth": ["error", 4],
      eqeqeq: ["error", "always", { null: "ignore" }],
      "prefer-const": "error",
      "no-var": "error",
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
    },
  },
  {
    // The barrel is the one module that re-exports the generated files.
    files: ["src/api/types.ts"],
    rules: { "no-restricted-imports": "off" },
  },
  {
    files: ["*.config.{js,ts}", "src/test/**/*.ts"],
    languageOptions: { globals: { ...globals.node } },
  },
);

import js from "@eslint/js";
import { defineConfig } from "eslint/config";
import jsxA11y from "eslint-plugin-jsx-a11y-x";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

/** The one module that may assert a type. It turns untyped input into wire types. */
const BOUNDARY = "src/api/boundary.ts";
/** The one module that may use the network, and the boundary's `responseBody`. */
const CLIENT = "src/api/client.ts";
/** The one module that may import the generated files, to re-export them. */
const BARREL = "src/api/types.ts";

const USE_API_CLIENT = `Talk to the server through ${CLIENT} only.`;
const networkApis = ["fetch", "XMLHttpRequest", "WebSocket", "EventSource", "WebTransport"];

/** Packages that send requests. A list can only name the known ones. */
const httpClients = [
  "@apollo/client",
  "@microsoft/fetch-event-source",
  "@trpc/client",
  "axios",
  "cross-fetch",
  "eventsource",
  "got",
  "graphql-request",
  "http",
  "https",
  "isomorphic-fetch",
  "isomorphic-unfetch",
  "isomorphic-ws",
  "jquery",
  "ky",
  "needle",
  "node-fetch",
  "node:http",
  "node:https",
  "ofetch",
  "openapi-fetch",
  "openapi-react-query",
  "partysocket",
  "reconnecting-websocket",
  "redaxios",
  "request",
  "socket.io-client",
  "superagent",
  "undici",
  "unfetch",
  "urql",
  "whatwg-fetch",
  "wretch",
  "ws",
];
/** Each package, and whatever it exports below its name. */
const httpClient = `^(?:${httpClients.join("|").replaceAll(".", "\\.")})(?:$|/)`;

const httpClientImports = { regex: httpClient, message: USE_API_CLIENT };
const generatedImports = {
  regex: "(?:^|/)generated/",
  message: `Import API types from ${BARREL}, not from generated/ directly.`,
};
const responseBodyImports = {
  regex: "(?:^|/)boundary(?:\\.\\w+)?$",
  importNames: ["responseBody"],
  message: `It trusts any value to be a response, so only ${CLIENT} may call it.`,
};
/**
 * @param {object[]} patterns
 * @returns {import("eslint").Linter.RulesRecord}
 */
const restrictImports = (...patterns) => ({ "no-restricted-imports": ["error", { patterns }] });

/** The same for `import()`, which `no-restricted-imports` does not look at. */
const dynamicImports = [
  {
    selector: "ImportExpression[source.type!='Literal']",
    message: "Write the module's name as a string, so that this configuration can check it.",
  },
  {
    selector: `ImportExpression[source.value=/${httpClient.replaceAll("/", "\\/")}/]`,
    message: USE_API_CLIENT,
  },
  {
    selector: "ImportExpression[source.value=/(?:^|\\/)(?:boundary(?:\\.\\w+)?$|generated\\/)/]",
    message: "Import this module with an `import` declaration, which shows what is used.",
  },
];
const typePredicates = {
  selector: "TSTypePredicate",
  message: `A type predicate is an unchecked claim. Narrow in place, or put the check in ${BOUNDARY}.`,
};
/** Naming the brand is how a value could be given one without an assertion. */
const brands = {
  selector:
    ":matches(Identifier[name='__brand'], Literal[value='__brand'], TemplateElement[value.cooked='__brand'])",
  message: `Get ids from a response, or from parseId in ${BOUNDARY}.`,
};
/**
 * @param {{ selector: string, message: string }[]} rules
 * @returns {import("eslint").Linter.RulesRecord}
 */
const restrictSyntax = (...rules) => ({ "no-restricted-syntax": ["error", ...rules] });
/**
 * On any object, so that `const w = window` changes nothing.
 * @param {string[]} names
 * @returns {import("eslint").Linter.RulesRecord}
 */
const restrictProperties = (names) => ({
  "no-restricted-properties": [
    "error",
    ...names.map((property) => ({ property, message: USE_API_CLIENT })),
  ],
});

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
  // Comments in the code cannot turn a rule off, or on.
  { linterOptions: { noInlineConfig: true } },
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
      ...restrictSyntax(brands),
    },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    extends: [reactHooks.configs.flat.recommended, jsxA11y.configs.strict],
    languageOptions: { globals: globals.browser },
    rules: {
      ...restrictImports(httpClientImports, generatedImports, responseBodyImports),
      "no-restricted-globals": [
        "error",
        ...networkApis.map((name) => ({ name, message: USE_API_CLIENT })),
      ],
      ...restrictProperties([...networkApis, "sendBeacon"]),
      ...restrictSyntax(...dynamicImports, typePredicates, brands),
    },
  },
  {
    files: [CLIENT],
    rules: {
      ...restrictImports(httpClientImports, generatedImports),
      "no-restricted-globals": "off",
      // `navigator.sendBeacon` has no global form to use instead.
      ...restrictProperties(networkApis),
      ...restrictSyntax(...dynamicImports, brands),
    },
  },
  {
    files: [BARREL],
    rules: restrictImports(httpClientImports, responseBodyImports),
  },
  {
    files: [BOUNDARY],
    rules: {
      ...restrictSyntax(...dynamicImports),
      "@typescript-eslint/consistent-type-assertions": [
        "error",
        { assertionStyle: "as", objectLiteralTypeAssertions: "never" },
      ],
    },
  },
  {
    files: ["*.config.{js,ts}", "{tooling,e2e,scripts}/**/*.ts"],
    languageOptions: { globals: globals.node },
  },
);

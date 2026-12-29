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
/** The one module that the rest gets wire types from. */
const BARREL = "src/api/types.ts";
/** Its parts: the only modules that may import the generated files, to re-export them. */
const BARREL_PARTS = "src/api/wire/*.ts";
/** The one module that may name what the desktop app puts into the window. */
const DESKTOP = "src/lib/desktop.ts";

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

/**
 * An import nobody may write in the files a block covers.
 * @typedef {{ regex: string, importNames?: string[], message: string }} ImportBan
 * @typedef {{ selector: string, message: string }} SyntaxBan
 */

/** @type {ImportBan} */
const httpClientImports = { regex: httpClient, message: USE_API_CLIENT };
/** @type {ImportBan} */
const generatedImports = {
  regex: "(?:^|/)generated/",
  message: `Import API types from ${BARREL}, not from generated/ directly.`,
};
/** @type {ImportBan} */
const barrelPartImports = {
  regex: "(?:^|/)wire/",
  message: `Import API types from ${BARREL}, not from one of its parts.`,
};
/** @type {ImportBan} */
const responseBodyImports = {
  regex: "(?:^|/)boundary(?:\\.\\w+)?$",
  importNames: ["responseBody"],
  message: `It trusts any value to be a response, so only ${CLIENT} may call it.`,
};
/** @type {ImportBan} */
const networkImports = {
  regex: "(?:^|/)client(?:\\.\\w+)?$",
  importNames: ["createRequest", "createUpload", "openSocket"],
  message:
    "Use `request`, `uploadFile` or `openWorkspaceEvents` from src/api/, which know the server's routes.",
};
/**
 * Into a folder and out of it again, which would hide the other end from the rules below.
 * @type {ImportBan}
 */
const detours = {
  regex: "(?:^|/)(?!\\.{1,2}/)[^/]+/\\.{1,2}(?:/|$)",
  message: "Write the path without the detour.",
};
/** @type {ImportBan} */
const featureInternals = {
  regex: "^(?:@/|(?:\\.{1,2}/)+)features/[^/]+/.",
  message: "Import a feature through its index.ts: `@/features/<name>`.",
};
/**
 * The editor's libraries write to shared documents, where a mistake reaches everybody on the page.
 * @type {ImportBan}
 */
const editorLibraries = {
  regex: "^(?:@tiptap/|prosemirror-|yjs$|y-|lib0(?:/|$))",
  message: "Only src/editor/ may use Tiptap, ProseMirror and Yjs.",
};
/** @type {ImportBan} */
const editorInternals = {
  regex: "^(?:@/|(?:\\.{1,2}/)+)editor/.",
  message: "Import the editor through its index.ts: `@/editor`.",
};
const everywhere = [
  httpClientImports,
  generatedImports,
  barrelPartImports,
  responseBodyImports,
  networkImports,
  detours,
  featureInternals,
  editorLibraries,
  editorInternals,
];

/**
 * The layers under src/: `lib` <- `ui`, `api` <- `editor` <- `features` <- `app`. Each may import
 * what is to its left. This is the ban on the folders a layer may not reach, through `@/` or `../`.
 * @param {string[]} folders
 * @returns {ImportBan}
 */
const noImportsOf = (...folders) => ({
  regex: `^(?:@/|(?:\\.{1,2}/)*\\.\\./)(?:${folders.join("|")})(?:/|$)`,
  message: `This layer may not import from ${folders.join(", ")}: lib <- ui, api <- editor <- features <- app.`,
});
/**
 * What a feature needs of the app: who is signed in, and where to draw in the shell.
 * @type {ImportBan}
 */
const appInternals = {
  regex: "^@/app(?!/(?:session|sidebar-slot|topbar-slot)$)",
  message: "Of the app, a feature may import only session, sidebar-slot and topbar-slot.",
};
/**
 * The quick note is there at once, in a small window: the bundle check holds how little it loads,
 * and this says which import would break that.
 * @type {ImportBan}
 */
const heavyCode = {
  regex: "^@/(?:editor|features)(?:/|$)",
  message: "The quick note loads neither the editor nor another feature: use lib, ui and api.",
};
/**
 * A relative import that leaves the feature, in a file `depth` folders below `src/features/`.
 * @param {number} depth
 * @returns {ImportBan}
 */
const climbing = (depth) => ({
  regex: `^(?:\\./)*(?:\\.\\./(?:\\./)*){${depth}}`,
  message: "Outside its own folder a feature imports through `@/`.",
});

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
 * What the desktop app puts into the window, by any way of naming it. One module reads it, so that
 * whatever the app gives a page is used in one place.
 */
const desktopName = {
  selector:
    ":matches(Identifier[name='zettelDesktop'], Literal[value='zettelDesktop'], TemplateElement[value.cooked='zettelDesktop'])",
  message: `Ask ${DESKTOP} whether the desktop app is around the page.`,
};
/** The code of a screen, fetched so that no test can wait for it when it ends. */
const unwatchedCode = {
  selector:
    "ImportExpression:not(CallExpression[callee.name='fetched'] > ArrowFunctionExpression > ImportExpression)",
  message:
    "Fetch the code of a screen with fetched(() => import(…)) from @/lib/fetched-code: a test waits for that.",
};
/**
 * @param {SyntaxBan[]} rules
 * @returns {import("eslint").Linter.RulesRecord}
 */
const restrictSyntax = (...rules) => ({ "no-restricted-syntax": ["error", ...rules] });
/**
 * Bans imports, and the same modules in `import()`, which `no-restricted-imports` does not look at.
 * Both rules replace the ones of an earlier block, so a block names every ban that applies to it.
 * @param {ImportBan[]} imports
 * @param {SyntaxBan[]} syntax
 * @returns {import("eslint").Linter.RulesRecord}
 */
const restrict = (imports, syntax) => ({
  "no-restricted-imports": ["error", { patterns: imports }],
  ...restrictSyntax(
    {
      selector: "ImportExpression[source.type!='Literal']",
      message: "Write the module's name as a string, so that this configuration can check it.",
    },
    ...imports.map(({ regex, message }) => ({
      selector: `ImportExpression[source.value=/${regex.replaceAll("/", "\\/")}/]`,
      message,
    })),
    ...syntax,
  ),
});
/**
 * Everything but the bans that do not apply.
 * @param {ImportBan[]} exceptions
 */
const everywhereBut = (...exceptions) => everywhere.filter((ban) => !exceptions.includes(ban));

const claims = [typePredicates, brands, desktopName];
const aboveApi = noImportsOf("ui", "editor", "features", "app");
const belowUi = noImportsOf("ui", "api", "editor", "features", "app");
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
    ignores: [
      "dist/**",
      "coverage/**",
      "node_modules/**",
      "src/api/generated/**",
      "src/lib/title-index/wasm/**",
    ],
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
      // The router's own signals are thrown, and are not Errors.
      "@typescript-eslint/only-throw-error": [
        "error",
        {
          allow: [
            {
              from: "package",
              package: "@tanstack/router-core",
              name: ["NotFoundError", "Redirect"],
            },
          ],
        },
      ],
      complexity: ["error", 15],
      "max-depth": ["error", 4],
      eqeqeq: ["error", "always", { null: "ignore" }],
      ...restrictSyntax(brands, desktopName),
    },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    extends: [reactHooks.configs.flat.recommended, jsxA11y.configs.strict],
    languageOptions: { globals: globals.browser },
    rules: {
      ...restrict(everywhere, claims),
      "no-restricted-globals": [
        "error",
        ...networkApis.map((name) => ({ name, message: USE_API_CLIENT })),
      ],
      ...restrictProperties([...networkApis, "sendBeacon"]),
    },
  },
  {
    files: ["src/lib/**"],
    rules: restrict([...everywhere, belowUi], claims),
  },
  {
    // It alone names what the desktop app puts into the window, and its test plays the app.
    files: [DESKTOP, "src/lib/desktop.test.ts"],
    rules: restrict([...everywhere, belowUi], [typePredicates, brands]),
  },
  {
    files: ["src/ui/**"],
    rules: restrict([...everywhere, noImportsOf("api", "editor", "features", "app")], claims),
  },
  {
    files: ["src/api/**"],
    rules: restrict([...everywhereBut(networkImports), aboveApi], claims),
  },
  {
    files: ["src/editor/**"],
    rules: restrict(
      [...everywhereBut(editorLibraries, editorInternals), noImportsOf("features", "app")],
      claims,
    ),
  },
  {
    // The page for trying the editor, which only a development server shows: it builds one itself.
    files: ["src/gallery/Editor.tsx", "src/gallery/editor-pages.ts", "src/gallery/editor-host.ts"],
    rules: restrict(everywhereBut(editorLibraries, editorInternals), claims),
  },
  ...[1, 2, 3, 4].map((depth) => ({
    files: [`src/features/${"*/".repeat(depth)}${depth === 4 ? "**/*" : "*"}`],
    rules: restrict([...everywhere, appInternals, climbing(depth)], claims),
  })),
  {
    files: ["src/features/capture/*"],
    rules: restrict([...everywhere, appInternals, climbing(1), heavyCode], claims),
  },
  {
    // Where the code of each screen is fetched.
    files: ["src/app/code.ts", "src/app/routes.tsx"],
    rules: restrict(everywhere, [...claims, unwatchedCode]),
  },
  {
    files: [CLIENT],
    rules: {
      ...restrict(
        [...everywhereBut(networkImports, responseBodyImports), aboveApi],
        [brands, desktopName],
      ),
      "no-restricted-globals": "off",
      // `navigator.sendBeacon` has no global form to use instead.
      ...restrictProperties(networkApis),
    },
  },
  {
    files: [BARREL],
    rules: restrict([...everywhereBut(networkImports, barrelPartImports), aboveApi], claims),
  },
  {
    files: [BARREL_PARTS],
    rules: restrict([...everywhereBut(networkImports, generatedImports), aboveApi], claims),
  },
  {
    files: [BOUNDARY],
    rules: {
      ...restrict([...everywhereBut(networkImports), aboveApi], [desktopName]),
      "@typescript-eslint/consistent-type-assertions": [
        "error",
        { assertionStyle: "as", objectLiteralTypeAssertions: "never" },
      ],
    },
  },
  {
    // Served as it is: a classic script, not a module.
    files: ["public/**/*.js"],
    languageOptions: { globals: globals.browser, sourceType: "script" },
  },
  {
    files: ["*.config.{js,ts}", "{tooling,e2e,scripts}/**/*.ts"],
    languageOptions: { globals: globals.node },
  },
);

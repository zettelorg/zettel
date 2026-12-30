import js from "@eslint/js";
import { defineConfig } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";

import { strictRules } from "../web/eslint.base.js";

/** The one module that opens something outside the app. */
const OUTSIDE = "src/main/outside.ts";
/** The one module that listens to pages. */
const IPC = "src/main/ipc.ts";
/** The one module that makes windows, with the settings that seal them. */
const WINDOWS = "src/main/windows.ts";
/** The one module that sends a request of the app's own. */
const ASK = "src/main/ask.ts";
const SESSIONS = "src/main/sessions.ts";
/** The one module that serves the pages of the app itself. */
const PAGES = "src/main/pages.ts";
const PRELOADS = "src/preload/**";
/** The one module that listens for the browser of the system, on this computer alone. */
const LISTENER = "src/main/sign-in/listener.ts";
/** The one module that asks or tells a person something in a window of the system. */
const ASKING = "src/main/asking.ts";

/**
 * The parts of Electron that only some modules may take, each with the files that may. A wall of the
 * app is one of these modules, and a second way around it is an import that this refuses.
 * @type {Record<string, string[]>}
 */
const confined = {
  shell: [OUTSIDE],
  ipcMain: [IPC],
  BrowserWindow: [WINDOWS],
  net: [ASK],
  session: [ASK, SESSIONS],
  ipcRenderer: [PRELOADS],
  contextBridge: [PRELOADS],
  dialog: [ASKING],
  // Nobody: other ways to a page, to the network or to another program than the ones above, and
  // what would update the app or tell somebody about it. All of Electron under one name is every part
  // of it, by a way that this list does not read.
  default: [],
  autoUpdater: [],
  BaseWindow: [],
  BrowserView: [],
  contentTracing: [],
  crashReporter: [],
  desktopCapturer: [],
  MessageChannelMain: [],
  netLog: [],
  protocol: [PAGES],
  utilityProcess: [],
  webContents: [],
  WebContentsView: [],
  webFrameMain: [],
};
const privileged = [...new Set(Object.values(confined).flat())];

/**
 * @typedef {{ regex: string, message: string }} ImportBan
 * @typedef {{ selector: string, message: string }} SyntaxBan
 */

/**
 * Modules by which a program reaches the network or another program. The shell asks nobody but the
 * chosen server, and that through Chromium.
 */
const waysOut = [
  "child_process",
  "cluster",
  "dgram",
  "dns",
  "http",
  "http2",
  "https",
  "inspector",
  // `createRequire` loads a module by a name that no rule here reads.
  "module",
  "net",
  "tls",
  "worker_threads",
];
/**
 * @param {string[]} modules
 * @returns {ImportBan}
 */
const banned = (modules) => ({
  regex: `^(?:node:)?(?:${modules.join("|")})(?:$|/)`,
  message: "The app asks nobody but the chosen server, and starts no other program.",
});
const noWaysOut = banned(waysOut);
/**
 * Electron has other names for itself (`electron/main`, `electron/common`), and every ban below is on the
 * one name. So the others are no names at all here.
 * @type {ImportBan}
 */
const oneName = {
  regex: "^electron/",
  message: "Electron is imported as `electron`, the one name that this configuration reads.",
};
/** @type {ImportBan & { allowImportNames: string[], allowTypeImports: boolean }} */
const onlyAServer = {
  regex: "^(?:node:)?http$",
  allowImportNames: ["createServer"],
  allowTypeImports: true,
  message: "This listens for one answer, and asks nobody anything.",
};
/** @type {ImportBan} */
const noNode = {
  regex: "^(?:node:|electron$)",
  message: "This runs in a page, or for one: it has neither Node nor Electron.",
};
/** @type {ImportBan} */
const onlyShared = {
  regex: "^\\.\\./(?!shared/)",
  message: "The screen and the scripts before a page share only src/shared/ with the rest.",
};

/** @type {SyntaxBan[]} */
const walls = [
  {
    selector: "Literal[value='certificate-error']",
    message: "An error of a certificate is never passed over.",
  },
  {
    selector: "ImportExpression",
    message: "Every module is named at the top of its file, where this configuration reads it.",
  },
];
const networkApis = ["fetch", "XMLHttpRequest", "WebSocket", "EventSource", "WebTransport"];
const NOBODY = "The app asks nobody but the chosen server.";

/**
 * What a file under src/ may not import: the parts of Electron that are not its own, and `more`.
 * @param {string | null} file
 * @param {ImportBan[]} more
 * @param {ImportBan} ways
 * @returns {import("eslint").Linter.RulesRecord}
 */
const restrict = (file, more, ways = noWaysOut) => ({
  "@typescript-eslint/no-restricted-imports": [
    "error",
    {
      paths: Object.entries(confined)
        .filter(([, files]) => file === null || !files.includes(file))
        .map(([name, files]) => ({
          name: "electron",
          importNames: [name],
          allowTypeImports: true,
          message:
            files.length === 0
              ? `Nothing in the app uses \`${name}\` of Electron.`
              : `Only ${files.join(" and ")} may use \`${name}\` of Electron.`,
        })),
      patterns: [ways, oneName, ...more],
    },
  ],
});

/**
 * The properties that no file of the app uses. `opening` are those that open something outside the app,
 * which differ for the one module that opens addresses.
 * @param {string[]} opening
 * @param {string} why
 * @returns {["error", ...{ property: string, message: string }[]]}
 */
const properties = (opening, why) => [
  "error",
  // `process.getBuiltinModule` hands out a module of Node by a name that no rule here reads.
  ...[...networkApis, "sendBeacon", "getBuiltinModule"].map((property) => ({
    property,
    message: NOBODY,
  })),
  ...opening.map((property) => ({ property, message: why })),
  ...["setCertificateVerifyProc", "executeJavaScript", "loadExtension"].map((property) => ({
    property,
    message: "This takes away a wall between a page and this computer.",
  })),
];

/**
 * Type-aware flat config, with the rules of `web/` (`strictRules`) and the same presets.
 * `tooling/eslint.test.ts` shows each rule named here failing on a bad example.
 */
export default defineConfig(
  { ignores: ["dist/**", "release/**", "node_modules/**"] },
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
    rules: strictRules,
  },
  {
    files: ["src/**"],
    rules: {
      ...restrict(null, []),
      "no-restricted-syntax": ["error", ...walls],
      "no-restricted-globals": ["error", ...networkApis.map((name) => ({ name, message: NOBODY }))],
      "no-restricted-properties": properties(
        ["openExternal", "openPath", "showItemInFolder"],
        `Only ${OUTSIDE} opens something outside the app, and only an ExternalLink.`,
      ),
    },
  },
  ...privileged.map((file) => ({ files: [file], rules: restrict(file, []) })),
  {
    // It makes a server, and `http` has nothing else for it: not what sends a request.
    files: [LISTENER],
    rules: restrict(null, [onlyAServer], banned(waysOut.filter((name) => name !== "http"))),
  },
  {
    files: [PRELOADS],
    languageOptions: { globals: globals.browser },
    rules: restrict(PRELOADS, [
      { regex: "^node:", message: "A script before a page runs in the sandbox, without Node." },
      onlyShared,
    ]),
  },
  {
    files: ["src/picker/**", "src/shared/**"],
    languageOptions: { globals: globals.browser },
    rules: restrict(null, [noNode, onlyShared]),
  },
  {
    files: [OUTSIDE],
    rules: {
      // The whole list once more, with one name less: a later entry for a rule takes the place of the
      // earlier one, and adds nothing to it.
      "no-restricted-properties": properties(
        ["openPath", "showItemInFolder"],
        "The app opens addresses in the system's browser, and no file.",
      ),
    },
  },
  {
    files: ["src/main/**"],
    languageOptions: { globals: globals.node },
  },
  {
    files: ["*.config.{js,ts}", "{tooling,e2e,scripts}/**/*.ts", "src/**/*.test.ts"],
    languageOptions: { globals: globals.node },
  },
);

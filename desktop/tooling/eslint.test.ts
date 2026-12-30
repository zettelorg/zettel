import { readFile } from "node:fs/promises";

import { describe, expect, it, vi } from "vitest";

import { broken } from "./lint.ts";

// Each case checks a module with its types, and the first one also loads the project: the time that
// `web/` gives its own tests of this kind.
vi.setConfig({ testTimeout: 120_000 });

const TS = "@typescript-eslint";
const IMPORTS = `${TS}/no-restricted-imports`;
const SHELL = "src/main/shell.ts";
const OUTSIDE = "src/main/outside.ts";
const BRIDGE = "src/preload/bridge.ts";
const PICKER = "src/picker/picker.ts";
const SHARED = "src/shared/bridge.ts";

/** Each part of Electron that only some modules take, with one of them, and a module that may not. */
const CONFINED = [
  ["shell", OUTSIDE, SHELL],
  ["ipcMain", "src/main/ipc.ts", SHELL],
  ["BrowserWindow", "src/main/windows.ts", SHELL],
  ["net", "src/main/ask.ts", SHELL],
  ["session", "src/main/ask.ts", SHELL],
  ["session", "src/main/sessions.ts", "src/main/windows.ts"],
  ["protocol", "src/main/pages.ts", "src/main/main.ts"],
  ["ipcRenderer", BRIDGE, "src/main/ipc.ts"],
  ["contextBridge", "src/preload/picker.ts", "src/main/windows.ts"],
  ["dialog", "src/main/asking.ts", SHELL],
] as const;

const NOBODYS = [
  "autoUpdater",
  "BaseWindow",
  "BrowserView",
  "contentTracing",
  "crashReporter",
  "desktopCapturer",
  "MessageChannelMain",
  "netLog",
  "utilityProcess",
  "webContents",
  "WebContentsView",
  "webFrameMain",
] as const;

const takes = (name: string): string =>
  `import { ${name} } from "electron"; void ${name}; export {};`;

describe("eslint refuses", () => {
  it.each(CONFINED)("%s of Electron outside its module", async (name, home, other) => {
    expect(await broken(home, takes(name)), home).not.toContain(IMPORTS);
    expect(await broken(other, takes(name)), other).toContain(IMPORTS);
    // Its type is for everybody: a type does nothing.
    const typed = `import type { ${name} } from "electron"; export type A = typeof ${name};`;
    expect(await broken(other, typed), "the type").not.toContain(IMPORTS);
  });

  it.each(["electron/main", "electron/common", "electron/renderer"])(
    "Electron by its other name %s, which no ban reads",
    async (module) => {
      for (const [name, home] of [
        ["ipcMain", "src/main/ipc.ts"],
        ["shell", SHELL],
        ["ipcRenderer", BRIDGE],
        ["app", "src/main/main.ts"],
      ] as const) {
        const taken = `import { ${name} } from "${module}"; void ${name}; export {};`;
        expect(await broken(home, taken), `${name} in ${home}`).toContain(IMPORTS);
      }
    },
  );

  it.each(NOBODYS)("%s of Electron everywhere", async (name) => {
    for (const path of [SHELL, OUTSIDE, "src/main/windows.ts", "src/main/ask.ts", BRIDGE]) {
      expect(await broken(path, takes(name)), path).toContain(IMPORTS);
    }
  });

  it.each([
    `import electron from "electron"; void electron.ipcMain; export {};`,
    `import * as electron from "electron"; void electron.ipcMain; export {};`,
    `import { ipcMain as listen } from "electron"; void listen; export {};`,
    `export { ipcMain } from "electron";`,
    `export * from "electron";`,
  ])("a part of Electron by another name: %s", async (code) => {
    expect(await broken(SHELL, code)).toContain(IMPORTS);
  });

  it("a module that is loaded by a name which nothing reads", async () => {
    expect(await broken(SHELL, `void import("electron"); export {};`)).toContain(
      "no-restricted-syntax",
    );
    const required = `const { ipcMain } = require("electron"); void ipcMain; export {};`;
    expect(await broken(SHELL, required)).toContain(`${TS}/no-require-imports`);
    const made = `import { createRequire } from "node:module"; void createRequire; export {};`;
    expect(await broken(SHELL, made)).toContain(IMPORTS);
  });

  it.each([
    `import { request } from "node:http"; void request;`,
    `import { request } from "https"; void request;`,
    `import { connect } from "node:net"; void connect;`,
    `import { connect } from "node:tls"; void connect;`,
    `import { connect } from "node:http2"; void connect;`,
    `import { createSocket } from "node:dgram"; void createSocket;`,
    `import { lookup } from "node:dns/promises"; void lookup;`,
    `import { spawn } from "node:child_process"; void spawn;`,
    `import { Worker } from "node:worker_threads"; void Worker;`,
    `import { open } from "node:inspector"; void open;`,
  ])("a way out of the app that is Node's: %s", async (code) => {
    for (const path of [SHELL, "src/main/ask.ts", OUTSIDE]) {
      expect(await broken(path, `${code} export {};`), path).toContain(IMPORTS);
    }
  });

  it("what sends a request, in the one module that listens for the browser", async () => {
    const LISTENER = "src/main/sign-in/listener.ts";
    const listens = `import { createServer, type Server } from "node:http"; export const f = (): Server => createServer();`;
    expect(await broken(LISTENER, listens)).toEqual([]);
    for (const code of [
      `import { request } from "node:http"; void request;`,
      `import { get } from "http"; void get;`,
      `import { Agent } from "node:http"; void Agent;`,
      `import http from "node:http"; void http;`,
      `import * as http from "node:http"; void http;`,
      `import { createServer } from "node:https"; void createServer;`,
      `import { createServer } from "node:net"; void createServer;`,
      `import { net } from "electron"; void net;`,
      `import { shell } from "electron"; void shell;`,
    ]) {
      expect(await broken(LISTENER, `${code} export {};`), code).toContain(IMPORTS);
    }
    // And nobody else listens.
    for (const path of [SHELL, "src/main/ask.ts", "src/main/sign-in/trips.ts"]) {
      expect(await broken(path, listens), path).toContain(IMPORTS);
    }
  });

  it("a module of Node that is asked for by its name, without an import", async () => {
    const code = `void process.getBuiltinModule("node:child_process"); export {};`;
    for (const path of [SHELL, "src/main/ask.ts", OUTSIDE]) {
      expect(await broken(path, code), path).toContain("no-restricted-properties");
    }
  });

  it.each([
    ["no-restricted-globals", `void fetch("https://example.org/");`],
    ["no-restricted-globals", `new WebSocket("wss://example.org/").close();`],
    ["no-restricted-globals", `new EventSource("https://example.org/").close();`],
    ["no-restricted-properties", `void globalThis.fetch("https://example.org/");`],
    [
      "no-restricted-properties",
      `const { fetch: get } = globalThis; void get("https://example.org/");`,
    ],
  ])("a request of the app's own (%s): %s", async (rule, code) => {
    for (const path of [SHELL, "src/main/ask.ts"]) {
      expect(await broken(path, `${code} export {};`), path).toContain(rule);
    }
  });

  it("a request from a page of the app, or from a script before a page", async () => {
    for (const path of [PICKER, BRIDGE]) {
      const rules = await broken(path, `void fetch("https://example.org/"); export {};`);
      expect(rules, path).toContain("no-restricted-globals");
      const beacon = `navigator.sendBeacon("https://example.org/"); export {};`;
      expect(await broken(path, beacon), path).toContain("no-restricted-properties");
    }
  });

  it("an error of a certificate that is listened to, which is how one is passed over", async () => {
    const code = `import { app } from "electron"; app.on("certificate-error", (event) => { event.preventDefault(); }); export {};`;
    expect(await broken("src/main/main.ts", code)).toContain("no-restricted-syntax");
    const proc = `import type { Session } from "electron"; export const f = (s: Session) => { s.setCertificateVerifyProc((_request, done) => { done(0); }); };`;
    expect(await broken("src/main/sessions.ts", proc)).toContain("no-restricted-properties");
  });

  it.each([
    `import type { WebContents } from "electron"; export const f = (c: WebContents) => c.executeJavaScript("1");`,
    `import type { Session } from "electron"; export const f = (s: Session) => s.loadExtension("/tmp/x");`,
    `import type { Shell } from "electron"; export const f = (s: Shell) => s.openExternal("https://example.org/");`,
    `import type { Shell } from "electron"; export const f = (s: Shell) => s.openPath("/etc/passwd");`,
    `import type { Shell } from "electron"; export const f = (s: Shell) => { s.showItemInFolder("/etc/passwd"); };`,
  ])("a way through a wall: %s", async (code) => {
    expect(await broken(SHELL, code)).toContain("no-restricted-properties");
  });

  it("a file that is opened by the one module which opens addresses", async () => {
    const open = (member: string): string =>
      `import { shell } from "electron"; export const f = (a: string) => shell.${member}(a);`;
    expect(await broken(OUTSIDE, open("openExternal"))).not.toContain("no-restricted-properties");
    expect(await broken(OUTSIDE, open("openPath"))).toContain("no-restricted-properties");
    expect(await broken(OUTSIDE, open("showItemInFolder"))).toContain("no-restricted-properties");
    // It may open an address, and is held to everything else like any other module.
    for (const code of [
      `void globalThis.fetch("https://example.org/");`,
      `import type { WebContents } from "electron"; export const g = (c: WebContents) => c.executeJavaScript("1");`,
      `import type { Session } from "electron"; export const g = (s: Session) => { s.setCertificateVerifyProc((_request, done) => { done(0); }); };`,
    ]) {
      expect(await broken(OUTSIDE, `${code} export {};`), code).toContain(
        "no-restricted-properties",
      );
    }
  });

  it("Node, Electron and the main process in a page of the app and in what it shares", async () => {
    for (const path of [PICKER, SHARED]) {
      for (const code of [
        `import { readFileSync } from "node:fs"; void readFileSync;`,
        `import { app } from "electron"; void app;`,
        `import { NONE } from "../main/store.ts"; void NONE;`,
      ]) {
        expect(await broken(path, `${code} export {};`), `${path}: ${code}`).toContain(IMPORTS);
      }
    }
  });

  it("Node and the main process in a script before a page", async () => {
    for (const code of [
      `import { readFileSync } from "node:fs"; void readFileSync;`,
      `import { NONE } from "../main/store.ts"; void NONE;`,
      `import { shell } from "electron"; void shell;`,
    ]) {
      expect(await broken(BRIDGE, `${code} export {};`), code).toContain(IMPORTS);
    }
  });

  it("the rules that it shares with web/", async () => {
    const tone = `type Tone = "ok" | "down"; declare const tone: Tone;`;
    expect(await broken(SHELL, `${tone} switch (tone) { case "ok": break; } export {};`)).toContain(
      `${TS}/switch-exhaustiveness-check`,
    );
    const asserted = `declare const a: unknown; export const b = a as string;`;
    expect(await broken(SHELL, asserted)).toContain(`${TS}/consistent-type-assertions`);
    const floating = `declare function save(): Promise<void>; save(); export {};`;
    expect(await broken("scripts/steps.ts", floating)).toContain(`${TS}/no-floating-promises`);
    const tangled = `export function f(a: number) { ${"if (a > 1) a++; ".repeat(15)} return a; }`;
    expect(await broken(SHELL, tangled)).toContain("complexity");
  });

  it("a comment that turns a rule off", async () => {
    // In pieces, so that this file has no such comment in it for whoever counts them.
    for (const directive of [
      "int-disable-next-line no-restricted-globals",
      "int-disable",
      "int no-restricted-globals: off",
    ]) {
      const off = `/* esl${directive} */\n`;
      const rules = await broken(SHELL, `${off}void fetch("https://example.org/"); export {};`);
      expect(rules, off).toContain("no-restricted-globals");
    }
  });
});

it("eslint takes the code as it is", async () => {
  // The helper puts the content of a file back after each case, so this reads what is on the disk.
  for (const path of [SHELL, OUTSIDE, BRIDGE, PICKER, SHARED]) {
    const code = await readFile(new URL(`../${path}`, import.meta.url), "utf8");
    expect(await broken(path, code), path).toEqual([]);
  }
});

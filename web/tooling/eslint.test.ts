import { describe, expect, it } from "vitest";

import { broken } from "./lint";

const TS = "@typescript-eslint";
const UI = "src/App.tsx";
const TONE = `type Tone = "ok" | "down"; declare const tone: Tone;`;

describe("eslint refuses", () => {
  it.each([
    ["a missing case", `${TS}/switch-exhaustiveness-check`, `switch (tone) { case "ok": break; }`],
    [
      "a default standing in for a case",
      `${TS}/switch-exhaustiveness-check`,
      `switch (tone) { case "ok": break; default: break; }`,
    ],
    [
      "a default after every case",
      `${TS}/switch-exhaustiveness-check`,
      `switch (tone) { case "ok": break; case "down": break; default: break; }`,
    ],
  ])("%s", async (_what, rule, code) => {
    expect(await broken(UI, `${TONE} ${code} export {};`)).toEqual([rule]);
  });

  it.each([
    [`${TS}/no-floating-promises`, `declare function save(): Promise<void>; save(); export {};`],
    [
      `${TS}/no-misused-promises`,
      `declare function save(): Promise<void>; export const a = <button type="button" onClick={save}>Save</button>;`,
    ],
    [`${TS}/consistent-type-assertions`, `declare const a: unknown; export const b = a as string;`],
    [`${TS}/no-non-null-assertion`, `declare const a: string | null; export const b = a!.length;`],
    [`${TS}/no-unsafe-assignment`, `export const a: { b: string } = JSON.parse("{}");`],
    [`${TS}/restrict-template-expressions`, "declare const a: object; export const b = `${a}`;"],
    ["jsx-a11y-x/alt-text", `export const a = <img src="/a.png" />;`],
    [
      "jsx-a11y-x/no-static-element-interactions",
      `export const a = <div onClick={() => undefined} onKeyDown={() => undefined}>x</div>;`,
    ],
    [
      "react-hooks/rules-of-hooks",
      `import { useState } from "react"; export function A({ b }: { b: boolean }) { if (b) useState(0); return null; }`,
    ],
    ["no-restricted-imports", `export type { Info } from "./api/generated/Info";`],
    ["complexity", `export function f(a: number) { ${"if (a > 1) a++; ".repeat(15)} return a; }`],
  ])("%s", async (rule, code) => {
    const rules = await broken(UI, code);
    expect(rules).toContain(rule);
  });

  it.each([
    ["no-restricted-globals", `void fetch("/api/info");`],
    ["no-restricted-globals", `new EventSource("/api/events").close();`],
    ["no-restricted-properties", `void window.fetch("/api/info");`],
    ["no-restricted-properties", `void globalThis["fetch"]("/api/info");`],
    ["no-restricted-properties", `const { fetch: get } = window; void get("/api/info");`],
    ["no-restricted-properties", `const w = window; void w.fetch("/api/info");`],
    ["no-restricted-properties", `void document.defaultView?.fetch("/api/info");`],
    ["no-restricted-properties", `new globalThis.window.WebSocket("/ws").close();`],
    ["no-restricted-properties", `navigator.sendBeacon("/api/info");`],
    ["no-restricted-imports", `import axios from "axios"; void axios;`],
    ["no-restricted-imports", `import { request } from "node:http"; void request;`],
    ["no-restricted-imports", `export { Agent } from "undici/types";`],
    ["no-restricted-syntax", `void import("ky");`],
  ])("%s outside src/api/client.ts: %s", async (rule, code) => {
    for (const path of [UI, "src/api/types.ts"]) {
      expect(await broken(path, `${code} export {};`), path).toContain(rule);
    }
  });

  it("an HTTP client package even in src/api/client.ts", async () => {
    const code = `import axios from "axios"; void axios;`;
    expect(await broken("src/api/client.ts", code)).toContain("no-restricted-imports");
  });

  it.each([
    [UI, "./api/boundary"],
    ["src/api/types.ts", "./boundary"],
  ])("responseBody in %s, however it is imported", async (path, from) => {
    for (const code of [
      `import { responseBody } from "${from}"; void responseBody;`,
      `import { responseBody as trust } from "${from}.js"; void trust;`,
      `import * as boundary from "${from}"; void boundary;`,
      `export { responseBody } from "${from}";`,
      `export * from "${from}";`,
    ]) {
      expect(await broken(path, code), code).toContain("no-restricted-imports");
    }
    for (const specifier of [`"${from}"`, `"${from}.js"`, `\`${from}\``]) {
      const code = `void import(${specifier}); export {};`;
      expect(await broken(path, code), code).toContain("no-restricted-syntax");
    }
  });

  it.each([
    [UI, "./api/types"],
    ["src/api/keys.ts", "./types"],
    ["src/api/client.test.ts", "./types"],
  ])("a type predicate that makes up an id in %s", async (path, from) => {
    const predicate = (type: string) =>
      `import type { PageId } from "${from}"; export function isId(raw: string): ${type} { return raw !== ""; }`;
    expect(await broken(path, predicate("raw is PageId"))).toEqual(["no-restricted-syntax"]);
    expect(await broken(path, predicate("asserts raw is PageId"))).toContain(
      "no-restricted-syntax",
    );
  });

  it.each([
    `Object.assign("x", { __brand: "PageId" as const })`,
    `Object.assign("x", { "__brand": "PageId" as const })`,
    `Object.assign("x", { ["__brand"]: "PageId" as const })`,
    "Object.assign('x', { [`__brand`]: 'PageId' as const })",
  ])("an id made by naming its brand: %s", async (made) => {
    for (const [path, from] of [
      [UI, "./api/types"],
      ["src/api/client.ts", "./types"],
      ["tooling/compile.ts", "../src/api/types"],
    ] as const) {
      const code = `import type { PageId } from "${from}"; export const id: PageId = ${made};`;
      expect(await broken(path, code), path).toContain("no-restricted-syntax");
    }
  });

  it("a brand of one's own", async () => {
    const type = `export type Mine = { __brand: "PageId" } & string;`;
    expect(await broken(UI, type)).toContain("no-restricted-syntax");
    expect(await broken("src/api/boundary.ts", type)).not.toContain("no-restricted-syntax");
  });

  it("the code of a screen that is fetched where no test waits for it", async () => {
    const watched = `import { fetched } from "@/lib/fetched-code"; export const shell = fetched(() => import("./shell"));`;
    // Where it is fetched, and where the routes are, which could fetch it as well.
    for (const path of ["src/app/code.ts", "src/app/entrances.ts", "src/app/routes.tsx"]) {
      expect(await broken(path, watched), path).toEqual([]);
      for (const bare of [`() => import("./shell")`, `{ fetch: () => import("./shell") }`]) {
        const code = `export const shell = ${bare};`;
        expect(await broken(path, code), `${path}: ${bare}`).toEqual(["no-restricted-syntax"]);
      }
    }
  });

  it.each([
    `export const app = window.zettelDesktop;`,
    `export const app: unknown = Reflect.get(window, "zettelDesktop");`,
    "export const app: unknown = Reflect.get(window, `zettelDesktop`);",
    `const { zettelDesktop: app } = window; export { app };`,
    `const w = globalThis; export const app = w.zettelDesktop;`,
  ])("what the desktop app puts into the window, outside the module for it: %s", async (code) => {
    const others = [UI, "src/api/client.ts", "src/api/boundary.ts", "src/lib/storage.ts"];
    for (const path of [...others, "tooling/compile.ts"]) {
      expect(await broken(path, code), path).toContain("no-restricted-syntax");
    }
    for (const path of ["src/lib/desktop.ts", "src/lib/desktop.test.ts"]) {
      expect(await broken(path, code), path).not.toContain("no-restricted-syntax");
    }
  });

  it("nothing less because of a comment", async () => {
    const assertion = `declare const a: unknown; export const b = a as string;`;
    const rule = `${TS}/consistent-type-assertions`;
    // In two pieces, so that `ratchet:suppressions` does not count this file.
    for (const directive of [`int "${rule}": "off"`, `int-disable`, `int-disable ${rule}`]) {
      expect(await broken(UI, `/* esl${directive} */ ${assertion}`)).toContain(rule);
    }
  });
});

describe("eslint allows", () => {
  it("fetch and responseBody in src/api/client.ts", async () => {
    const code = `export { responseBody } from "./boundary"; void fetch("/api/info");`;
    expect(await broken("src/api/client.ts", code)).toEqual([]);
  });

  it("sendBeacon in src/api/client.ts, but no other detour", async () => {
    const beacon = `navigator.sendBeacon("/api/info"); export {};`;
    expect(await broken("src/api/client.ts", beacon)).toEqual([]);
    const detour = `void window.fetch("/api/info"); export {};`;
    expect(await broken("src/api/client.ts", detour)).toEqual(["no-restricted-properties"]);
  });

  it("parseId and a type predicate that no brand needs, where they belong", async () => {
    const parse = `import { parseId } from "./api/boundary"; export const id = parseId("PageId", "x");`;
    expect(await broken(UI, parse)).toEqual([]);
    const predicate = `export const isText = (a: unknown): a is string => typeof a === "string";`;
    expect(await broken("src/api/client.ts", predicate)).toEqual([]);
    expect(await broken("src/api/boundary.ts", predicate)).toEqual([]);
  });

  it("`as const` everywhere and other assertions only in the boundary module", async () => {
    const assertion = `declare const a: unknown; export const b = a as string;`;
    const rule = `${TS}/consistent-type-assertions`;
    expect(await broken(UI, "export const a = [1, 2] as const;")).toEqual([]);
    expect(await broken("src/api/boundary.ts", assertion)).toEqual([]);
    expect(await broken("src/api/client.ts", assertion)).toEqual([rule]);
    expect(await broken("src/api/boundary.ts", "export const a = {} as { b: 1 };")).toEqual([rule]);
  });

  it("a branded id and a number in a template, and a short event handler", async () => {
    const code = `
      import { useState } from "react";
      import type { PageId } from "./api/types";
      export function A({ id, n }: { id: PageId; n: number }) {
        const [open, setOpen] = useState(false);
        return <button type="button" onClick={() => setOpen(!open)}>{\`\${id} \${n}\`}</button>;
      }`;
    expect(await broken(UI, code)).toEqual([]);
  });

  // Each of these moves the view of the page, and nobody has asked for that.
  it.each([
    `export const a = (b: HTMLElement | null) => b?.focus();`,
    `export const a = (b: HTMLElement) => { b.focus({ preventScroll: true }); };`,
    `export const a = (b: HTMLElement) => { b["focus"](); };`,
    `export const a = (b: Element) => { b.scrollIntoView({ block: "center" }); };`,
    `import type { Editor } from "@tiptap/core"; export const a = ({ view }: Editor) => { view.focus(); };`,
    `import type { Editor } from "@tiptap/core"; export const a = (b: Editor) => b.chain().focus().run();`,
    `import type { Editor } from "@tiptap/core"; export const a = (b: Editor) => b.commands.focus("end");`,
  ])(
    "whatever gives the focus, or scrolls to something, by another way than the door: %s",
    async (code) => {
      for (const path of ["src/editor/ui/steps.ts", UI]) {
        expect(await broken(path, code), path).toContain("view/through-door");
      }
      for (const path of [
        "src/editor/focusText.ts",
        "src/lib/focus.ts",
        "src/editor/ui/history.test.ts",
      ]) {
        expect(await broken(path, code), path).not.toContain("view/through-door");
      }
    },
  );

  it("nothing of a change to the text that asks for its caret to be shown", async () => {
    const code = `import type { Editor } from "@tiptap/core"; export const a = (b: Editor) => b.chain().scrollIntoView().run();`;
    expect(await broken("src/editor/ui/steps.ts", code)).toEqual([]);
  });
});

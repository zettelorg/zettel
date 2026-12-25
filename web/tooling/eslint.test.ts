import { fileURLToPath } from "node:url";

import { ESLint } from "eslint";
import { describe, expect, it } from "vitest";

const eslint = new ESLint({ cwd: fileURLToPath(new URL("..", import.meta.url)) });

/**
 * Rules `code` breaks when it is the content of `path`. The path must be a file that exists: the
 * project service only type-checks files a tsconfig includes.
 */
async function broken(path: string, code: string): Promise<(string | null)[]> {
  const [result] = await eslint.lintText(code, { filePath: path });
  if (result === undefined) throw new Error(`eslint ignores ${path}`);
  return [...new Set(result.messages.map((message) => message.ruleId ?? message.message))];
}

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
    ["no-restricted-imports", `export type { Item } from "./api/generated/Item";`],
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
    ["no-restricted-properties", `navigator.sendBeacon("/api/info");`],
  ])("%s outside src/api/: %s", async (rule, code) => {
    expect(await broken(UI, `${code} export {};`)).toContain(rule);
  });
});

describe("eslint allows", () => {
  it("fetch in src/api/", async () => {
    expect(await broken("src/api/client.ts", `void fetch("/api/info"); export {};`)).toEqual([]);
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
      import type { ItemId } from "./api/types";
      export function A({ id, n }: { id: ItemId; n: number }) {
        const [open, setOpen] = useState(false);
        return <button type="button" onClick={() => setOpen(!open)}>{\`\${id} \${n}\`}</button>;
      }`;
    expect(await broken(UI, code)).toEqual([]);
  });
});

import { describe, expect, it } from "vitest";

import { broken } from "./lint";

const LIB = "src/lib/useMediaQuery.ts";
const PRIMITIVE = "src/ui/Icon.tsx";
const API = "src/api/keys.ts";
const FEATURE = "src/features/account/index.ts";
const APP = "src/app/router.tsx";
const everywhere = [LIB, PRIMITIVE, API, "src/api/client.ts", "src/api/boundary.ts", FEATURE, APP];

/** The same import, in each way it can be written. */
const spellings = (from: string) =>
  [`import * as it from "${from}"; void it;`, `export * from "${from}";`].map((code) => ({
    code,
    rule: "no-restricted-imports",
  }));

async function expectRefused(path: string, from: string) {
  for (const { code, rule } of spellings(from)) {
    expect(await broken(path, code), `${path}: ${code}`).toContain(rule);
  }
  const dynamic = `void import("${from}"); export {};`;
  expect(await broken(path, dynamic), `${path}: ${dynamic}`).toContain("no-restricted-syntax");
}

async function expectAllowed(path: string, from: string) {
  const rules = await broken(path, `import * as it from "${from}"; void it;`);
  expect(rules, `${path}: ${from}`).not.toContain("no-restricted-imports");
}

describe("layers", () => {
  it.each([
    [LIB, ["@/api/keys", "../api/keys", "@/ui", "@/features/auth", "@/app/session"]],
    [PRIMITIVE, ["@/api/keys", "../api/keys", "@/features/auth", "../app/session"]],
    [API, ["@/ui", "../ui/Icon", "@/features/auth", "@/app/session", "../app/session"]],
    ["src/api/client.ts", ["@/ui", "@/app/session"]],
    ["src/api/boundary.ts", ["@/ui", "@/app/session"]],
    ["src/api/types.ts", ["@/ui", "@/app/session"]],
  ])("%s may not import a layer above it", async (path, imports) => {
    for (const from of imports) await expectRefused(path, from);
  });

  it.each([
    [PRIMITIVE, ["@/lib/useMediaQuery", "../lib/useMediaQuery"]],
    [API, ["@/lib/storage", "./types"]],
    [FEATURE, ["@/lib/storage", "@/ui", "@/api/keys", "./pages"]],
    [APP, ["@/lib/storage", "@/ui", "@/api/keys", "@/features/auth", "./session"]],
  ])("%s may import the layers below it", async (path, imports) => {
    for (const from of imports) await expectAllowed(path, from);
  });
});

describe("features", () => {
  it("may import another feature, but only its index", async () => {
    await expectAllowed(FEATURE, "@/features/auth");
    await expectRefused(FEATURE, "@/features/auth/pages");
    await expectRefused(APP, "@/features/auth/pages");
    await expectRefused("src/App.tsx", "./features/auth/pages");
  });

  it("may not climb out of their own folder", async () => {
    for (const from of ["../auth", "../auth/pages", "./../auth", "../../app/session"]) {
      await expectRefused(FEATURE, from);
    }
  });

  it("may import what the app shares with them, and nothing else of it", async () => {
    for (const shared of ["session", "sidebar-slot", "topbar-slot"]) {
      await expectAllowed(FEATURE, `@/app/${shared}`);
    }
    for (const own of ["@/app/routes", "@/app/router", "@/app/session/x", "@/app"]) {
      await expectRefused(FEATURE, own);
    }
  });
});

describe("in every layer", () => {
  it.each(everywhere)("%s may not import generated/", async (path) => {
    await expectRefused(path, "@/api/generated/Item");
  });

  it.each(everywhere)("%s may not leave src/ through the alias", async (path) => {
    await expectRefused(path, "@/../tooling/lint");
  });

  it.each(everywhere)("%s may not import an HTTP client", async (path) => {
    await expectRefused(path, "axios");
  });

  it.each([LIB, PRIMITIVE, FEATURE, APP, "src/App.tsx"])(
    "%s may not make its own request or socket",
    async (path) => {
      for (const name of ["createRequest", "openSocket"]) {
        const code = `import { ${name} } from "@/api/client"; void ${name};`;
        expect(await broken(path, code), code).toContain("no-restricted-imports");
      }
    },
  );
});

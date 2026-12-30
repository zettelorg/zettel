import { describe, expect, it } from "vitest";

import { broken } from "./lint";

const LIB = "src/lib/useMediaQuery.ts";
const PRIMITIVE = "src/ui/Icon.tsx";
const API = "src/api/keys.ts";
const EDITOR = "src/editor/schema/nodes.ts";
const FEATURE = "src/features/account/index.ts";
const APP = "src/app/router.tsx";
const BARREL = "src/api/types.ts";
const BARREL_PART = "src/api/wire/a-h.ts";
const everywhere = [
  LIB,
  PRIMITIVE,
  API,
  "src/api/client.ts",
  "src/api/boundary.ts",
  BARREL,
  EDITOR,
  FEATURE,
  APP,
];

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
    [LIB, ["@/api/keys", "../api/keys", "@/ui", "@/editor", "@/features/auth", "@/app/session"]],
    [PRIMITIVE, ["@/api/keys", "../api/keys", "@/editor", "@/features/auth", "../app/session"]],
    [API, ["@/ui", "../ui/Icon", "@/editor", "@/features/auth", "@/app/session", "../app/session"]],
    [EDITOR, ["@/features/auth", "@/app/session", "../../app/session"]],
    ["src/api/client.ts", ["@/ui", "@/app/session"]],
    ["src/api/boundary.ts", ["@/ui", "@/app/session"]],
    [BARREL, ["@/ui", "@/app/session"]],
    [BARREL_PART, ["@/ui", "@/app/session"]],
  ])("%s may not import a layer above it", async (path, imports) => {
    for (const from of imports) await expectRefused(path, from);
  });

  it.each([
    [PRIMITIVE, ["@/lib/useMediaQuery", "../lib/useMediaQuery"]],
    [API, ["@/lib/storage", "./types"]],
    [EDITOR, ["@/lib/storage", "@/ui", "@/api/keys", "../flat/model"]],
    [FEATURE, ["@/lib/storage", "@/ui", "@/api/keys", "@/editor", "./pages"]],
    [APP, ["@/lib/storage", "@/ui", "@/api/keys", "@/editor", "@/features/auth", "./session"]],
  ])("%s may import the layers below it", async (path, imports) => {
    for (const from of imports) await expectAllowed(path, from);
  });
});

describe("the editor", () => {
  const libraries = ["@tiptap/core", "@tiptap/pm/state", "prosemirror-model", "yjs", "y-protocols"];

  it("alone may use the libraries that write to shared documents", async () => {
    for (const from of [...libraries, "y-protocols/awareness", "lib0/encoding"]) {
      await expectAllowed(EDITOR, from);
      for (const path of [LIB, FEATURE, APP]) await expectRefused(path, from);
    }
  });

  it("has one door", async () => {
    for (const path of [FEATURE, APP]) await expectRefused(path, "@/editor/collab/body");
    await expectRefused("src/App.tsx", "./editor/collab/body");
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
    for (const shared of ["session", "sidebar-slot", "topbar-slot", "panel-slot"]) {
      await expectAllowed(FEATURE, `@/app/${shared}`);
    }
    for (const own of ["@/app/routes", "@/app/router", "@/app/session/x", "@/app"]) {
      await expectRefused(FEATURE, own);
    }
  });
});

describe("the quick note", () => {
  const NOTE = "src/features/capture/index.ts";

  it("loads neither the editor nor another feature", async () => {
    for (const from of ["@/editor", "@/features/tree", "@/features/page"]) {
      await expectRefused(NOTE, from);
    }
  });

  it("is a feature in everything else", async () => {
    for (const from of ["@/lib/storage", "@/ui", "@/api/keys", "@/app/session", "./note"]) {
      await expectAllowed(NOTE, from);
    }
    for (const from of ["@/app/routes", "../auth", "@/api/generated/Info"]) {
      await expectRefused(NOTE, from);
    }
  });
});

describe("in every layer", () => {
  it.each(everywhere)("%s may not import generated/", async (path) => {
    await expectRefused(path, "@/api/generated/Info");
  });

  it("but the parts of the barrel of wire types, which nobody but the barrel imports", async () => {
    await expectAllowed(BARREL_PART, "../generated/Info");
    await expectAllowed(BARREL, "./wire/a-h");
    for (const path of everywhere.filter((path) => path !== BARREL)) {
      await expectRefused(path, "@/api/wire/a-h");
    }
    await expectRefused(API, "./wire/a-h");
    await expectRefused(BARREL_PART, "../wire/i-o");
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
      for (const name of ["createRequest", "createUpload", "openSocket"]) {
        const code = `import { ${name} } from "@/api/client"; void ${name};`;
        expect(await broken(path, code), code).toContain("no-restricted-imports");
      }
    },
  );
});

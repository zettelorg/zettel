import { readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, it } from "vitest";

import { PICKER_PAGE } from "../shared/picker.ts";

import { fileFor } from "./page-files.ts";

it("gives the screen that chooses a server its own files", () => {
  expect(fileFor(PICKER_PAGE)).toEqual(["picker/index.html", "text/html; charset=utf-8"]);
  expect(fileFor("zettel-app://picker/picker.js")).toEqual([
    "picker/picker.js",
    "text/javascript; charset=utf-8",
  ]);
  expect(fileFor("zettel-app://picker/icon.png?x=1#y")).toEqual(["icons/icon.png", "image/png"]);
});

it.each([
  "zettel-app://picker/",
  "zettel-app://picker/main.cjs",
  "zettel-app://picker/bridge.cjs",
  "zettel-app://picker/../main.cjs",
  "zettel-app://picker/%2e%2e/main.cjs",
  "zettel-app://picker/picker/index.html",
  "zettel-app://picker//index.html",
  "zettel-app://picker/index.html/",
  "zettel-app://picker/constructor",
  "zettel-app://picker/__proto__",
  "zettel-app://other/index.html",
  "zettel-app://picker:80/index.html",
  "https://picker/index.html",
  "file:///index.html",
  "",
])("gives out nothing for %j", (address) => {
  expect(fileFor(address)).toBeNull();
});

it("has every file that the page of the picker names", () => {
  const page = readFileSync(join(import.meta.dirname, "../picker/index.html"), "utf8");
  const named = [...page.matchAll(/(?:href|src)="([^"]+)"/g)].map(([, file]) => file ?? "");
  expect(named.length).toBeGreaterThan(3);
  for (const file of named) {
    expect(fileFor(new URL(file, PICKER_PAGE).href), file).not.toBeNull();
  }
});

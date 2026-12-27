/**
 * `mise run gen:icons`: writes every file of Zettel's icon from the one drawing,
 * `src/lib/app-icon/drawing.ts`, in the colours of the light theme. `scripts/icons/files.ts` has the
 * list of them.
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { bytesOf, made } from "./icons/files.ts";

const root = join(import.meta.dirname, "../..");
const tokens = readFileSync(join(root, "web/src/ui/styles/tokens.css"), "utf8");

for (const file of made(tokens)) {
  const bytes = bytesOf(file);
  mkdirSync(dirname(join(root, file.path)), { recursive: true });
  writeFileSync(join(root, file.path), bytes);
  console.log(`${file.path}: ${bytes.length} bytes`);
}

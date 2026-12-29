import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

import { ESLint } from "eslint";

const desktop = new URL("..", import.meta.url);
const eslint = new ESLint({ cwd: fileURLToPath(desktop) });

/**
 * The rules that `code` breaks when it is the content of `path`. The path is a file that exists: only a
 * file that a tsconfig includes is checked with its types.
 */
export async function broken(path: string, code: string): Promise<(string | null)[]> {
  const [result] = await eslint.lintText(code, { filePath: path });
  // The service of the project keeps `code` as the content of the file. Put the real content back, or
  // the next case would import this one.
  await eslint.lintText(await readFile(new URL(path, desktop), "utf8"), { filePath: path });
  if (result === undefined) throw new Error(`eslint ignores ${path}`);
  return [...new Set(result.messages.map((message) => message.ruleId ?? message.message))];
}

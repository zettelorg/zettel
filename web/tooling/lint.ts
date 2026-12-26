import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

import { ESLint } from "eslint";

const web = new URL("..", import.meta.url);
const eslint = new ESLint({ cwd: fileURLToPath(web) });

/**
 * Rules `code` breaks when it is the content of `path`. The path must be a file that exists: the
 * project service only type-checks files a tsconfig includes.
 */
export async function broken(path: string, code: string): Promise<(string | null)[]> {
  const [result] = await eslint.lintText(code, { filePath: path });
  // The project service keeps `code` as the file's content. Put the real content back, or the next
  // case would import this one.
  await eslint.lintText(await readFile(new URL(path, web), "utf8"), { filePath: path });
  if (result === undefined) throw new Error(`eslint ignores ${path}`);
  return [...new Set(result.messages.map((message) => message.ruleId ?? message.message))];
}

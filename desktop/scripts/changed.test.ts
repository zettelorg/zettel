/**
 * The step of CI itself, `node scripts/changed.ts`, run as the task runs it: in a repository of its own
 * that has the script, with what GitHub says of a run, and a file for what the step tells the workflow.
 * The decision has its own tests (`tested.test.ts`); this one holds that the script writes what was decided.
 */
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, it, vi } from "vitest";

import { Folder } from "./folder.ts";
import type { Run } from "./tested.ts";

// The script is a program of its own, and git is started a dozen times for its repository.
vi.setConfig({ testTimeout: 60_000 });

/** The script and what it imports, which is all that it needs: it installs nothing. */
const FILES = ["changed.ts", "tested.ts", "steps.ts"];

/** A repository that has the script on main, as the real one has. */
function withScript(): Folder {
  const folder = new Folder();
  for (const file of FILES) {
    folder.write(`desktop/scripts/${file}`, readFileSync(join(import.meta.dirname, file), "utf8"));
  }
  folder.commit("the script");
  return folder;
}

/** Runs the script of that repository, and gives what it wrote for the workflow and for the log. */
function told(folder: Folder, run: Run): { output: string; log: string } {
  const output = join(mkdtempSync(join(tmpdir(), "zettel-desktop-output-")), "output");
  writeFileSync(output, "");
  const log = execFileSync(process.execPath, [join(folder.at, "desktop/scripts/changed.ts")], {
    encoding: "utf8",
    env: { ...process.env, ...run, GITHUB_OUTPUT: output },
  });
  return { output: readFileSync(output, "utf8"), log };
}

it("tells the workflow no for a pull request that changes nothing of the jobs, and says why", () => {
  const folder = withScript();
  folder.branch((work) => work.write("docs/notes.md", "second\n"));
  const { output, log } = told(folder, folder.merged());
  expect(output).toBe("desktop=no\n");
  expect(log).toMatch(/^desktop=no: none of the 1 files/);
});

it("tells the workflow yes for a pull request that changes a file of theirs", () => {
  const folder = withScript();
  folder.branch((work) => work.write("desktop/src/app.ts", "second\n"));
  const { output, log } = told(folder, folder.merged());
  expect(output).toBe("desktop=yes\n");
  expect(log).toBe("desktop=yes: the pull request changes desktop/src/app.ts\n");
});

it("tells the workflow yes for the same commit when it is main that is built", () => {
  const folder = withScript();
  folder.branch((work) => work.write("docs/notes.md", "second\n"));
  const run = folder.merged();
  const pushed = { ...run, GITHUB_EVENT_NAME: "push", GITHUB_REF: "refs/heads/main" };
  expect(told(folder, pushed).output).toBe("desktop=yes\n");
});

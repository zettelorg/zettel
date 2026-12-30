/**
 * A repository of git for a test, as a pull request finds one: a first commit on main, a branch with the
 * work, and the merge of the two that GitHub checks out for a run.
 */
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { decide, repositoryIn, type Run } from "./tested.ts";

/** A repository in a folder of its own, with nothing of the settings of whoever runs the tests. */
export class Folder {
  readonly at = mkdtempSync(join(tmpdir(), "zettel-desktop-tested-"));
  readonly #settings = join(mkdtempSync(join(tmpdir(), "zettel-desktop-git-")), "config");

  constructor() {
    writeFileSync(this.#settings, "");
    this.git("init", "--quiet", "--initial-branch=main");
    for (const path of [
      "crates/db/lib.rs",
      "desktop/src/app.ts",
      "desktop/old.ts",
      "docs/notes.md",
    ]) {
      this.write(path, "first\n");
    }
    this.commit("first");
  }

  get #env(): NodeJS.ProcessEnv {
    const who = { NAME: "Ana", EMAIL: "ana@example.org" };
    return {
      ...process.env,
      GIT_CONFIG_GLOBAL: this.#settings,
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: who.NAME,
      GIT_AUTHOR_EMAIL: who.EMAIL,
      GIT_COMMITTER_NAME: who.NAME,
      GIT_COMMITTER_EMAIL: who.EMAIL,
    };
  }

  git(...given: string[]): string {
    return execFileSync("git", given, { cwd: this.at, encoding: "utf8", env: this.#env }).trim();
  }

  /** The number that git ends with for a command that answers by it, as `diff --quiet` does. */
  ends(...given: string[]): number | null {
    return spawnSync("git", given, { cwd: this.at, env: this.#env }).status;
  }

  write(path: string, text: string): void {
    mkdirSync(dirname(join(this.at, path)), { recursive: true });
    writeFileSync(join(this.at, path), text);
  }

  move(from: string, to: string): void {
    mkdirSync(dirname(join(this.at, to)), { recursive: true });
    renameSync(join(this.at, from), join(this.at, to));
  }

  remove(path: string): void {
    rmSync(join(this.at, path));
  }

  commit(what: string): void {
    this.git("add", "--all");
    this.git("commit", "--quiet", "--message", what);
  }

  /** A branch from main with one commit, as somebody opens a pull request. */
  branch(change: (folder: this) => void): void {
    this.git("checkout", "--quiet", "-b", "work", "main");
    change(this);
    this.commit("the work");
  }

  /** Main goes on meanwhile. */
  main(change: (folder: this) => void): void {
    this.git("checkout", "--quiet", "main");
    change(this);
    this.commit("main goes on");
    this.git("checkout", "--quiet", "work");
  }

  /** What GitHub checks out for the pull request: the merge of the branch into main as it is now. */
  merged(): Run {
    this.git("checkout", "--quiet", "--detach", "main");
    this.git("merge", "--quiet", "--no-ff", "--message", "merge", "work");
    return {
      GITHUB_EVENT_NAME: "pull_request",
      GITHUB_REF: "refs/pull/7/merge",
      GITHUB_SHA: this.git("rev-parse", "HEAD"),
      GITHUB_BASE_REF: "main",
    };
  }

  decide(run: Run): string {
    const { answer, why } = decide(run, repositoryIn(this.at));
    return `${answer}: ${why}`;
  }
}

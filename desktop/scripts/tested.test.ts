import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { expect, it, vi } from "vitest";

import { decide, type Repository, repositoryIn, type Run, tested, TESTED } from "./tested.ts";

// A test with a repository of its own starts git a dozen times, and a machine of Windows takes a tenth of a
// second for each start. So such a test has one repository, and far more time than it needs.
vi.setConfig({ testTimeout: 60_000 });

it("takes a folder with all that is in it, and a file by its whole name", () => {
  for (const path of [
    "desktop/package.json",
    "desktop/src/main/main.ts",
    ".github/actions/setup/action.yml",
    ".github/workflows/ci.yaml",
    "LICENSE",
    "web/src/lib/desktop.ts",
  ]) {
    expect(tested(path), path).toBe(true);
  }
  for (const path of [
    "desktop",
    "desktop.md",
    "desktops/package.json",
    "docs/desktop/notes.md",
    ".github/actions/setup.yml",
    ".github/workflows/ci.yaml.orig",
    "LICENSE.md",
    "docs/LICENSE",
    "web/src/lib/desktop.test.ts",
    "web/src/lib/",
    "crates/db/src/lib.rs",
    "",
  ]) {
    expect(tested(path), path).toBe(false);
  }
});

/** A repository that nobody may ask: the answer is known without it. */
const unasked: Repository = {
  head() {
    throw new Error("asked for the commit");
  },
  changedSince() {
    throw new Error("asked for the changes");
  },
};

it("runs the jobs for whatever is not a pull request, without a look at what changed", () => {
  for (const event of ["push", "workflow_dispatch", "schedule", "pull_request_target", ""]) {
    const run = { GITHUB_EVENT_NAME: event, GITHUB_REF: "refs/pull/7/merge", GITHUB_SHA: "0" };
    expect(decide(run, unasked).answer, event).toBe("yes");
  }
  expect(decide({}, unasked).answer).toBe("yes");
});

it("says nothing by a list that does not have itself, for any run", () => {
  const without = TESTED.filter((entry) => entry !== "desktop/");
  expect(without).toHaveLength(TESTED.length - 1);
  for (const event of ["push", "pull_request"]) {
    const run = { GITHUB_EVENT_NAME: event, GITHUB_REF: "refs/pull/7/merge", GITHUB_SHA: "0" };
    expect(() => decide(run, unasked, without)).toThrow("does not have desktop/scripts/tested.ts");
    expect(() => decide(run, unasked, [])).toThrow("does not have desktop/scripts/tested.ts");
  }
  expect(decide({ GITHUB_EVENT_NAME: "push" }, unasked, ["desktop/scripts/"]).answer).toBe("yes");
});

it("goes by the list that it is given", () => {
  const changed: Repository = {
    head: () => ({ id: "1", parents: ["2", "3"] }),
    changedSince: (parent) =>
      parent === "2" ? ["docs/notes.md", "web/src/app.ts"] : ["desktop/a"],
  };
  const run = {
    GITHUB_EVENT_NAME: "pull_request",
    GITHUB_REF: "refs/pull/7/merge",
    GITHUB_SHA: "1",
  };
  expect(decide(run, changed).answer).toBe("no");
  expect(decide(run, changed, ["desktop/", "web/src/app.ts"]).why).toBe(
    "the pull request changes web/src/app.ts",
  );
  expect(decide(run, changed, ["desktop/", "web/src/"]).answer).toBe("yes");
  expect(decide(run, changed, ["desktop/", "web/src/app"]).answer).toBe("no");
});

it("runs them for a pull request of which it is not the merge that is checked out", () => {
  for (const ref of ["refs/heads/main", "refs/pull/7/head", "refs/pull/x/merge", undefined]) {
    const run = { GITHUB_EVENT_NAME: "pull_request", GITHUB_REF: ref, GITHUB_SHA: "0" };
    expect(decide(run, unasked).answer, String(ref)).toBe("yes");
  }
});

/** A repository in a folder of its own, with nothing of the settings of whoever runs the tests. */
class Folder {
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

  git(...given: string[]): string {
    const who = { NAME: "Ana", EMAIL: "ana@example.org" };
    return execFileSync("git", given, {
      cwd: this.at,
      encoding: "utf8",
      env: {
        ...process.env,
        GIT_CONFIG_GLOBAL: this.#settings,
        GIT_CONFIG_NOSYSTEM: "1",
        GIT_AUTHOR_NAME: who.NAME,
        GIT_AUTHOR_EMAIL: who.EMAIL,
        GIT_COMMITTER_NAME: who.NAME,
        GIT_COMMITTER_EMAIL: who.EMAIL,
      },
    }).trim();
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
    };
  }

  decide(run: Run): string {
    const { answer, why } = decide(run, repositoryIn(this.at));
    return `${answer}: ${why}`;
  }
}

it("leaves the jobs out for a pull request that changes nothing of theirs", () => {
  const folder = new Folder();
  folder.branch((work) => {
    work.write("crates/db/lib.rs", "second\n");
    work.write("docs/desktop/new.md", "new\n");
  });
  expect(folder.decide(folder.merged())).toBe(
    "no: none of the 2 files that the pull request changes is one that the desktop app is tested with",
  );
});

const CHANGES: [string, string, (work: Folder) => void][] = [
  ["changes", "desktop/src/app.ts", (work) => work.write("desktop/src/app.ts", "second\n")],
  ["adds", "desktop/src/new.ts", (work) => work.write("desktop/src/new.ts", "new\n")],
  ["removes", "desktop/old.ts", (work) => work.remove("desktop/old.ts")],
  ["moves away", "desktop/old.ts", (work) => work.move("desktop/old.ts", "docs/old.ts")],
  ["changes, by its whole name,", "LICENSE", (work) => work.write("LICENSE", "new\n")],
];

it.each(CHANGES)("runs them for a pull request that %s a file of theirs", (_how, name, change) => {
  const folder = new Folder();
  folder.branch((work) => {
    work.write("crates/db/lib.rs", "second\n");
    change(work);
  });
  expect(folder.decide(folder.merged())).toBe(`yes: the pull request changes ${name}`);
});

it("reads a name that git would write in quotes", () => {
  const folder = new Folder();
  folder.branch((work) => work.write("desktop/src/naïve file.ts", "new\n"));
  expect(folder.decide(folder.merged())).toMatch(/^yes: the pull request changes desktop\/src\/na/);
});

it("counts what the pull request changes, and not what main has changed meanwhile", () => {
  const behind = new Folder();
  behind.branch((work) => work.write("docs/notes.md", "second\n"));
  behind.main((main) => main.write("desktop/src/app.ts", "of main\n"));
  expect(behind.decide(behind.merged())).toMatch(/^no: none of the 1 files/);
});

it("counts the same after a merge of main into the branch, which brings that file along", () => {
  const caught = new Folder();
  caught.branch((work) => work.write("docs/notes.md", "second\n"));
  caught.main((main) => main.write("desktop/src/app.ts", "of main\n"));
  caught.git("merge", "--quiet", "--no-ff", "--message", "main into the work", "main");
  expect(caught.decide(caught.merged())).toMatch(/^no: none of the 1 files/);
});

it("counts a pull request that takes back what main has done to such a file as one that changes it", () => {
  const back = new Folder();
  back.branch((work) => work.write("docs/notes.md", "second\n"));
  back.main((main) => main.write("desktop/src/app.ts", "of main\n"));
  back.git("merge", "--quiet", "--no-ff", "--message", "main into the work", "main");
  back.write("desktop/src/app.ts", "first\n");
  back.commit("back");
  expect(back.decide(back.merged())).toBe("yes: the pull request changes desktop/src/app.ts");
});

it("runs them when the commit is not what a pull request is checked out as", () => {
  const folder = new Folder();
  folder.branch((work) => work.write("docs/notes.md", "second\n"));
  const run = folder.merged();
  expect(folder.decide({ ...run, GITHUB_SHA: folder.git("rev-parse", "work") })).toBe(
    "yes: another commit is checked out than the one of the run",
  );

  // The branch itself, which is no merge: its one parent is not the base of the pull request.
  folder.git("checkout", "--quiet", "--detach", "work");
  expect(folder.decide({ ...run, GITHUB_SHA: folder.git("rev-parse", "HEAD") })).toBe(
    "yes: the commit has 1 parents here, and the merge of a pull request has two",
  );
});

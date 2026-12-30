import { expect, it, vi } from "vitest";

import { Folder } from "./folder.ts";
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
  // Whatever mise takes a task or a tool from, and what says how git hands a file out, in any folder.
  for (const path of [
    ".mise/config.toml",
    ".mise/mise.lock",
    ".mise/config.local.toml",
    ".mise/tasks/ci/desktop/changed",
    ".mise/config.quiet.toml",
    // A file that names an environment, and the files that mise then reads for it.
    ".miserc.toml",
    ".miserc.local.toml",
    ".config/miserc.toml",
    "mise.quiet.toml",
    ".mise.quiet.toml",
    "mise.quiet.local.toml",
    ".config/mise.quiet.toml",
    "mise.toml",
    ".mise.toml",
    "mise.local.toml",
    ".mise.local.toml",
    "mise/config.toml",
    ".config/mise.toml",
    ".config/mise.local.toml",
    ".config/mise/conf.d/more.toml",
    ".tool-versions",
    "mise-tasks/ci",
    ".mise-tasks/ci/desktop/changed",
    ".gitattributes",
    "web/.gitattributes",
    "web/src/ui/.gitattributes",
  ]) {
    expect(tested(path), path).toBe(true);
  }
  for (const path of [
    "desktop",
    "desktop.md",
    "web/mise.toml",
    "web/.miserc.toml",
    "docs/.config/miserc.toml",
    "docs/mise.toml.md",
    "promise.toml",
    ".config/promise/mise.toml",
    ".config/nextest.toml",
    ".gitattributes.md",
    "web/gitattributes",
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

/** What GitHub says of a run for a pull request for main. */
const PULL = {
  GITHUB_EVENT_NAME: "pull_request",
  GITHUB_REF: "refs/pull/7/merge",
  GITHUB_SHA: "0",
  GITHUB_BASE_REF: "main",
};

/** A repository that nobody may ask: the answer is known without it. */
const unasked: Repository = {
  head() {
    throw new Error("asked for the commit");
  },
  changedSince() {
    throw new Error("asked for the changes");
  },
};

it("runs the jobs for whatever is neither a pull request nor a tag, without a look at what changed", () => {
  for (const event of ["push", "workflow_dispatch", "schedule", "pull_request_target", ""]) {
    const run = { ...PULL, GITHUB_EVENT_NAME: event };
    expect(decide(run, unasked).answer, event).toBe("yes");
  }
  expect(decide({}, unasked).answer).toBe("yes");
});

/** A run for a tag, with the commit that is checked out in the folder. */
const tagged = (folder: Folder, tag = "1.2.3"): Run => ({
  GITHUB_EVENT_NAME: "push",
  GITHUB_REF: `refs/tags/${tag}`,
  GITHUB_SHA: folder.git("rev-parse", "HEAD"),
});

/** A repository whose last commit is a release, with what else that commit changes. */
function release(more?: (folder: Folder) => void): Folder {
  const folder = new Folder();
  folder.write(".release-please-manifest.json", '{".":"1.2.3"}\n');
  folder.write("CHANGELOG.md", "1.2.3\n");
  more?.(folder);
  folder.commit("chore(release): 1.2.3");
  return folder;
}

it("leaves the jobs out for the tag of a release, and runs them for main at the same commit", () => {
  const folder = release();
  const run = tagged(folder);
  expect(folder.decide(run)).toBe(
    "no: the commit of the release changes the version and the changelog alone",
  );
  expect(folder.decide({ ...run, GITHUB_REF: "refs/heads/main" })).toMatch(/^yes: /);
  expect(folder.decide({ ...run, GITHUB_EVENT_NAME: "workflow_dispatch" })).toMatch(/^yes: /);
  expect(folder.decide({ ...run, GITHUB_SHA: "0" })).toMatch(/^yes: another commit/);
  // A list with one of the two files on it: the jobs read what the release changes.
  const { answer } = decide(run, repositoryIn(folder.at), [...TESTED, "CHANGELOG.md"]);
  expect(answer).toBe("yes");
});

it("runs them for a tag that is not three numbers, without a look at what changed", () => {
  for (const tag of ["v1.2.3", "1.2", "1.2.3-rc.1", "01.2.3", "1.2.3/x", "main", ""]) {
    const run = { GITHUB_EVENT_NAME: "push", GITHUB_REF: `refs/tags/${tag}`, GITHUB_SHA: "0" };
    expect(decide(run, unasked).answer, tag).toBe("yes");
  }
});

it("runs them for the tag of a commit that changes more than a release does, or no version", () => {
  for (const path of ["desktop/src/app.ts", "crates/db/lib.rs", "docs/notes.md"]) {
    const folder = release((more) => more.write(path, "second\n"));
    expect(folder.decide(tagged(folder))).toBe(`yes: the commit of the release changes ${path}`);
  }
  const other = new Folder();
  other.write("CHANGELOG.md", "by hand\n");
  other.commit("no release");
  expect(other.decide(tagged(other))).toBe(
    "yes: the commit does not change .release-please-manifest.json",
  );
});

it("runs them for the tag of a merge, and of a commit whose parent is not there", () => {
  const folder = new Folder();
  expect(folder.decide(tagged(folder))).toMatch(/^yes: the commit has 0 parents here/);
  folder.branch((work) => work.write(".release-please-manifest.json", '{".":"1.2.3"}\n'));
  folder.merged();
  expect(folder.decide(tagged(folder))).toMatch(/^yes: the commit has 2 parents here/);
});

it("says nothing by a list that does not have itself, for any run", () => {
  const without = TESTED.filter((entry) => entry !== "desktop/");
  expect(without).toHaveLength(TESTED.length - 1);
  for (const event of ["push", "pull_request"]) {
    const run = { ...PULL, GITHUB_EVENT_NAME: event };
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
  const run = { ...PULL, GITHUB_SHA: "1" };
  expect(decide(run, changed).answer).toBe("no");
  expect(decide(run, changed, ["desktop/", "web/src/app.ts"]).why).toBe(
    "the pull request changes web/src/app.ts",
  );
  expect(decide(run, changed, ["desktop/", "web/src/"]).answer).toBe("yes");
  expect(decide(run, changed, ["desktop/", "web/src/app"]).answer).toBe("no");
});

it("runs them for a pull request of which it is not the merge that is checked out", () => {
  for (const ref of ["refs/heads/main", "refs/pull/7/head", "refs/pull/x/merge", undefined]) {
    const run = { ...PULL, GITHUB_REF: ref };
    expect(decide(run, unasked).answer, String(ref)).toBe("yes");
  }
});

it("runs them for a pull request that is for another branch than main, without a look at what changed", () => {
  for (const base of ["release", "main2", "refs/heads/main", "", undefined]) {
    const run = { ...PULL, GITHUB_BASE_REF: base };
    expect(decide(run, unasked).answer, String(base)).toBe("yes");
  }
  expect(decide({ ...PULL, GITHUB_BASE_REF: "work" }, unasked).why).toBe(
    "the pull request is for another branch than main (work)",
  );
});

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

/**
 * The jobs of the desktop app are left out of a pull request that changes none of the files on one list
 * (`scripts/tested.ts`). So the list has to name everything that those jobs read, or a change would go
 * untested. This holds it against the ways by which the package reaches a file outside of itself: the
 * workflow, the tasks, the paths that are written in its files, and what goes into the container.
 */
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { posix } from "node:path";

import { describe, expect, it, vi } from "vitest";

import { Folder } from "../scripts/folder.ts";
import { DECIDES, OF_MISE, tested, TESTED } from "../scripts/tested.ts";

import { fromRepo, job, REPO } from "./repo.ts";

const PACKAGE = "desktop/";
const WORKFLOW = ".github/workflows/ci.yaml";
const TASKS = ".mise/config.toml";

// One test here has a repository of its own, and starts git some forty times (`scripts/tested.test.ts`).
vi.setConfig({ testTimeout: 60_000 });

/** What a path from the root of the repository is: a file or a folder that is there, or nothing. */
function kind(path: string): "file" | "folder" | "nothing" {
  const at = new URL(path, REPO);
  if (!existsSync(at)) return "nothing";
  return statSync(at).isDirectory() ? "folder" : "file";
}

/** Whether the list has this file, or all of this folder. */
function covered(path: string): boolean {
  const what = kind(path);
  if (what === "nothing") return false;
  return tested(what === "folder" && !path.endsWith("/") ? `${path}/` : path);
}

describe("the list", () => {
  it("names files and folders that are there, each once and as git writes them", () => {
    expect(new Set(TESTED).size).toBe(TESTED.length);
    for (const entry of TESTED) {
      expect(entry, entry).toMatch(/^[\w@.-]+(?:\/[\w@.-]+)*\/?$/);
      expect(entry.split("/"), entry).not.toContain(".");
      expect(entry.split("/"), entry).not.toContain("..");
      expect(kind(entry), entry).toBe(entry.endsWith("/") ? "folder" : "file");
    }
    expect(tested(`${PACKAGE}package.json`)).toBe(true);
  });

  it("takes a file of mise by how its path begins, and the repository has such files in .mise/ alone", () => {
    const likeMise = (folder: string): string[] =>
      readdirSync(new URL(folder, REPO))
        .map((name) => `${folder}${name}`)
        .filter((path) => OF_MISE.some((begins) => path.startsWith(begins)));
    // What mise reads today. Whatever else begins like these would be read as well, or looks as if.
    expect(likeMise("")).toEqual([".mise"]);
    expect(likeMise(".config/")).toEqual([]);
    for (const begins of OF_MISE) expect(tested(begins), begins).toBe(true);
  });

  it("is the only way to a file of the repository for a test of this folder", () => {
    expect(fromRepo("LICENSE").length).toBeGreaterThan(0);
    // A file that is there, and that the jobs are not run for.
    for (const path of ["README.md", "web/src/main.tsx", "crates/api/src/lib.rs"]) {
      expect(kind(path), path).toBe("file");
      expect(() => fromRepo(path), path).toThrow(`${path} is not in TESTED`);
    }
  });
});

/** One task of mise as its file has it: from its heading to the next one. */
function task(name: string): string {
  const [, after] = fromRepo(TASKS).split(`\n[tasks."${name}"]\n`);
  if (after === undefined) throw new Error(`no task ${name}`);
  return after.split(/\n\[/)[0] ?? "";
}

/** The tasks that a task waits for, and those in turn. */
function withAll(names: readonly string[]): string[] {
  const all = new Set<string>();
  const open = [...names];
  for (let name = open.pop(); name !== undefined; name = open.pop()) {
    if (all.has(name)) continue;
    all.add(name);
    const depends = /^depends = \[(?<names>.*)\]$/m.exec(task(name))?.groups?.["names"] ?? "";
    open.push(...[...depends.matchAll(/"([^"]+)"/g)].map(([, other]) => other ?? ""));
  }
  return [...all].sort();
}

describe("the jobs", () => {
  const workflow = fromRepo(WORKFLOW);
  const desktop = job(workflow, "desktop");
  const run = [...desktop.matchAll(/^ +- run: mise run (\S+)$/gm)].map(([, name]) => name ?? "");

  it("begin with files of the list: the workflow, its action, the tasks and the tools", () => {
    const actions = [...desktop.matchAll(/uses: \$\/(\.github\/actions\/[\w-]+)$/gm)];
    expect(actions.length).toBeGreaterThan(0);
    for (const [, folder] of actions) expect(covered(folder ?? ""), folder).toBe(true);
    // The action installs the tools that the job names, from these two.
    expect(desktop).toContain("tools: node pnpm");
    for (const file of [WORKFLOW, TASKS, ".mise/mise.lock"]) expect(tested(file), file).toBe(true);
  });

  it("run tasks that stay in the package", () => {
    expect(run).toEqual([
      "lint:desktop",
      "check:desktop",
      "test:desktop",
      "test:desktop:app",
      "build:desktop",
    ]);
    expect(withAll(run)).toEqual([...run, "desktop:install"].sort());
    for (const name of withAll(run)) {
      const lines = task(name).split("\n");
      expect(lines, name).toContain('dir = "desktop"');
      // One command of pnpm, which is a script of package.json or the install: no path, so none that leads out.
      const commands = lines.filter((line) => line.startsWith("run"));
      expect(commands.join("\n"), name).toMatch(/^run = "pnpm [\w: -]+"$/);
    }
  });

  // Every line of the job `changes`, the task that it runs and the condition of the jobs are held where
  // every commit is checked, and not here, in a job that `changes` can leave out: `ci:parity`
  // (crates/xtask/src/ci_decider.rs, ci_left_out.rs). What is held here is that the paths which that job
  // asks git for are the ones that make the answer, which only this package knows.
  const doubt = /^ {8}run: (?<command>git diff --quiet HEAD\^1 HEAD -- (?<paths>.+))$/m.exec(
    job(workflow, "changes"),
  )?.groups;

  it("are left out by a no that git is asked about once more, for everything that makes the answer", () => {
    expect(doubt?.["paths"]).toBe(DECIDES.join(" "));
    // Each of them is on the list, so a true answer about a change to one is never "no".
    for (const path of DECIDES) {
      const plain = /^'(?<begins>.+)\*'$/.exec(path)?.groups?.["begins"];
      expect(plain === undefined ? covered(path) : tested(plain), path).toBe(true);
    }
    // The script, with what it imports, and the task that runs it.
    const script = /^run = "node (?<path>\S+)"$/m.exec(task("ci:desktop:changed"))?.groups?.[
      "path"
    ];
    expect(DECIDES).toContain(posix.dirname(`${PACKAGE}${script ?? ""}`));
    const imported = [...fromRepo(`${PACKAGE}scripts/changed.ts`).matchAll(/from "(\.[^"]+)"/g)];
    expect(imported.map(([, path]) => path)).toEqual(["./steps.ts", "./tested.ts"]);
  });

  it("are not left out by a no about a change to something that makes the answer", () => {
    const [git, ...given] = (doubt?.["command"] ?? "").split(" ").map((word) => {
      return word.replace(/^'(.*)'$/, "$1");
    });
    expect(git).toBe("git");
    const folder = new Folder();
    /** How the command ends for a commit that changes this file alone: 1 is "something differs". */
    const endsFor = (path: string): number | null => {
      folder.write(path, `${path}\n`);
      folder.commit(path);
      return folder.ends(...given);
    };
    for (const path of [
      "desktop/scripts/changed.ts",
      "desktop/scripts/tested.ts",
      ".github/workflows/ci.yaml",
      ".github/actions/setup/action.yml",
      ".mise/config.toml",
      ".miserc.toml",
      "mise.quiet.toml",
      "mise-tasks/ci/desktop/changed",
      ".config/miserc.toml",
      ".tool-versions",
    ]) {
      expect(endsFor(path), path).toBe(1);
    }
    for (const path of ["docs/notes.md", "web/mise.toml", "desktop/src/app.ts", "promise.toml"]) {
      expect(endsFor(path), path).toBe(0);
    }
    // And for the commit that GitHub checks out for a pull request: the merge, against main.
    folder.branch((work) => work.write("desktop/scripts/steps.ts", "second\n"));
    folder.merged();
    expect(folder.ends(...given)).toBe(1);
  });
});

/** The folders of the package that are made, not written, and that git does not have. */
const MADE = new Set(["node_modules", "dist", "release", "test-results"]);
/** The files that have text in which a path can be written. */
const TEXT = /(?:\.(?:ts|js|json|yaml|html|css|dockerignore)|\/Dockerfile)$/;

/** Every file of text in the package, by its path from the root of the repository. */
function sources(folder = PACKAGE): string[] {
  return readdirSync(new URL(folder, REPO), { withFileTypes: true }).flatMap((entry) => {
    if (entry.isDirectory()) return MADE.has(entry.name) ? [] : sources(`${folder}${entry.name}/`);
    return TEXT.test(`${folder}${entry.name}`) ? [`${folder}${entry.name}`] : [];
  });
}

/** A path that begins by going up: `..`, alone or with more behind it. Not the three dots of a spread. */
const UP = /(?<![\w./@-])\.\.(?!\.)(?:\/[\w@.-]*)*/g;

/** Where a path leads from a folder, as a path from the root, or null if that is outside the repository. */
function from(folder: string, path: string): string | null {
  const to = posix.normalize(posix.join(folder, path)).replace(/\/$/, "");
  if (to === ".." || to.startsWith("../")) return null;
  return to === "." ? "" : to;
}

interface Reach {
  readonly file: string;
  readonly to: string;
}

/**
 * Every place outside the package that a path in one of its files leads to. A path counts from the folder of
 * its file, as an import does, or from the folder of the package, where its scripts are started: taken the
 * second way it counts only if something is there.
 */
function reaches(): Reach[] {
  const found: Reach[] = [];
  for (const file of sources()) {
    const text = readFileSync(new URL(file, REPO), "utf8");
    for (const [path] of text.matchAll(UP)) {
      const beside = from(posix.dirname(file), path);
      const started = from(PACKAGE, path);
      if (beside !== null && !`${beside}/`.startsWith(PACKAGE)) found.push({ file, to: beside });
      if (started !== null && started !== "" && !`${started}/`.startsWith(PACKAGE)) {
        if (kind(started) !== "nothing") found.push({ file, to: started });
      }
    }
  }
  return found;
}

describe("the package", () => {
  const all = reaches();

  it("writes no path to a file outside of itself that is not on the list", () => {
    const outside = all.filter(({ to }) => to !== "");
    expect(outside.map(({ to }) => to)).toContain("web/tsconfig.base.json");
    expect(outside.filter(({ to }) => !covered(to))).toEqual([]);
  });

  it("names the root of the repository in two places, for three that are known", () => {
    const root = all.filter(({ to }) => to === "").map(({ file }) => file);
    expect([...new Set(root)].sort()).toEqual([
      "desktop/scripts/steps.ts",
      "desktop/tooling/repo.ts",
    ]);
    const taking = (name: string, module: string): string[] => {
      const imported = new RegExp(`import \\{[^}]*\\b${name}\\b[^}]*\\} from "\\./${module}\\.ts"`);
      return sources().filter((file) => imported.test(readFileSync(new URL(file, REPO), "utf8")));
    };
    // The folder in which git is asked what a pull request changes, and what the container is built from.
    expect(taking("ROOT", "steps")).toEqual([
      "desktop/scripts/changed.ts",
      "desktop/scripts/run.ts",
    ]);
    expect(taking("REPO", "repo")).toEqual(["desktop/tooling/tested.test.ts"]);
    const whole = /import \* as \w+ from "\.\/(?:steps|repo)\.ts"/;
    for (const file of sources()) {
      expect(readFileSync(new URL(file, REPO), "utf8"), file).not.toMatch(whole);
    }
  });

  it("takes nothing into its container that is not on the list", () => {
    const dockerfile = fromRepo("desktop/e2e/Dockerfile");
    const copied = [...dockerfile.matchAll(/^COPY (?!--from=)(?<given>.+)$/gm)].flatMap((line) =>
      (line.groups?.["given"] ?? "").split(/\s+/).slice(0, -1),
    );
    // What the Dockerfile may see of the repository at all is in the file beside it.
    const seen = fromRepo("desktop/e2e/Dockerfile.dockerignore")
      .split("\n")
      .flatMap((line) => (line.startsWith("!") ? [line.slice(1)] : []));
    expect(copied.length).toBeGreaterThan(3);
    expect(seen.length).toBeGreaterThan(3);
    for (const path of [...copied, ...seen]) expect(covered(path), path).toBe(true);
    expect(dockerfile).not.toMatch(/^ADD |type=bind/m);
  });
});

/**
 * What the jobs of the desktop app in CI read (`desktop` of .github/workflows/ci.yaml), and whether a run has
 * something for them to test.
 *
 * A pull request that changes none of these files cannot change what those jobs find, so they are left out
 * for it. So they are for the tag of a release, whose commit changes the version and the changelog alone. For
 * main and for a run by hand they always run. `changed.ts` says which it is to the workflow, in a job of its
 * own.
 *
 * `TESTED` is the one list. `tooling/tested.test.ts` holds it against what this package reaches for outside
 * of itself, and a test of `tooling/` reads a file of the repository through `tooling/repo.ts`, which gives
 * none that is not on it. A file of mise counts by how its path begins (`OF_MISE`), and what makes the
 * answer itself is `DECIDES`.
 */
import { execFileSync } from "node:child_process";

/**
 * A name that ends with a slash is a folder with all that is in it, any other name is one file. They are
 * written from the root of the repository with forward slashes, as git writes them.
 */
export const TESTED = [
  // The package, with this list.
  "desktop/",
  // What starts the jobs and says what they run: the workflow and the action that each job begins with.
  ".github/workflows/ci.yaml",
  ".github/actions/setup/",
  // What is built into the app, or packed beside it.
  "LICENSE",
  "web/src/ui/styles/tokens.css",
  // The settings that this package has in common with web/.
  "web/eslint.base.js",
  "web/tsconfig.base.json",
  // What the tests of tooling/ compare the package with.
  ".github/workflows/desktop-release.yaml",
  ".github/workflows/release-please.yaml",
  ".renovaterc.json5",
  "api/openapi.json",
  "docs/desktop.md",
  "web/package.json",
  "web/src/features/sso/app-search.ts",
  "web/src/features/sso/leave.ts",
  "web/src/lib/desktop.ts",
] as const;

/**
 * How the path of a file of mise begins, from the root of the repository. The tasks of the jobs and the
 * versions of Node and pnpm with their checksums are in `.mise/`, and mise takes a task, a tool or a
 * setting from many more places, from some of them before those: a pull request that makes one of them
 * changes what the jobs run.
 *
 * Seen with mise 2026.11.16, each in a folder of its own with a task of the same name in it:
 * `mise.toml`, `.mise.toml`, their `.local` forms, `mise/`, `.mise/`, `.config/mise.toml`, `.config/mise/`,
 * `.tool-versions`, the folders of tasks that are files (`mise-tasks/`, `.mise-tasks/`), and the files that
 * tell mise to read more of them: `.miserc.toml`, `.miserc.local.toml` and `.config/miserc.toml` name an
 * environment, for which `mise.<name>.toml` and its like are read as well. Every one of these begins in
 * one of four ways, and so does whatever else is named like them. A file of mise that begins in another
 * way has to be added: nothing finds that but whoever reads what a new mise brings.
 */
export const OF_MISE = ["mise", ".mise", ".config/mise", ".tool-versions"] as const;

/**
 * What makes the answer, as git is asked for it (each one a pathspec): this script with what it imports,
 * the workflow and the action that its jobs begin with, and every file of mise. A "no" for a pull request
 * that changes one of these is the word of what it changes about itself. The job that asks does not take
 * it: after this script it asks git itself, with these paths written in the workflow, and fails if one of
 * them differs (`changes` in ci.yaml; `ci:parity` holds that step, and `tooling/tested.test.ts` that its
 * paths are these).
 */
export const DECIDES: readonly string[] = [
  "desktop/scripts",
  ".github/workflows/ci.yaml",
  ".github/actions/setup",
  ...OF_MISE.map((begins) => `'${begins}*'`),
];

/**
 * A file that says how git hands out the files of the folder that it is in: with which ends of line, and
 * what is text. It counts in every folder, since a file of the list may be in any.
 */
const HANDS_OUT = ".gitattributes";

/** Whether a change to this file is one that the jobs have to see. */
export function tested(path: string, list: readonly string[] = TESTED): boolean {
  if (path === HANDS_OUT || path.endsWith(`/${HANDS_OUT}`)) return true;
  if (OF_MISE.some((begins) => path.startsWith(begins))) return true;
  return list.some((entry) => (entry.endsWith("/") ? path.startsWith(entry) : path === entry));
}

/** This file. A list without it would be judged by itself: whoever takes it out is told so by nobody. */
const ITSELF = "desktop/scripts/tested.ts";

/** The name of what the workflow is told, and the two things that it can be told. */
export const OUTPUT = "desktop";
export type Answer = "yes" | "no";

export interface Decision {
  readonly answer: Answer;
  /** For whoever reads the log of the run. */
  readonly why: string;
}

/** What GitHub says about a run, in the environment of each of its steps. */
export interface Run {
  readonly GITHUB_EVENT_NAME?: string | undefined;
  readonly GITHUB_REF?: string | undefined;
  readonly GITHUB_SHA?: string | undefined;
  /** Of a pull request: the branch that it is to be merged into. */
  readonly GITHUB_BASE_REF?: string | undefined;
}

/** The commit that is checked out, and what it has changed since one of its parents. */
export interface Repository {
  head(): { readonly id: string; readonly parents: readonly string[] };
  changedSince(parent: string): readonly string[];
}

/**
 * For a pull request GitHub makes a commit of its own, the merge of the branch into its base as the base
 * is now, and names it with this ref. The first parent of that commit is the base, so what differs from it
 * is what the pull request changes, and nothing that a merge of main into the branch has brought along.
 */
const MERGED = /^refs\/pull\/\d+\/merge$/;

/**
 * The branch that everything is merged into. A pull request for another branch is compared with that
 * branch, and may be pointed at this one later without a new run: what it then brings to this branch was
 * never compared with it. So nothing is left out for such a pull request.
 */
const MAIN = "main";

const yes = (why: string): Decision => ({ answer: "yes", why });

/** The ref of the tag of a release, which is three numbers. */
const RELEASE = /^refs\/tags\/(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/;

/** Where release-please writes the version, which every release changes, and the one other file it writes. */
const VERSION = ".release-please-manifest.json";
const WRITTEN: readonly string[] = [VERSION, "CHANGELOG.md"];

const isTag = (run: Run): boolean => run.GITHUB_REF?.startsWith("refs/tags/") === true;

/**
 * Whether the jobs run for a tag. The commit of a release is one of main, and the run for main tests the app
 * there, on all three systems. The run for the tag begins seconds later, so it cannot ask how that ended. It
 * looks at the commit instead: if that changes nothing but what release-please writes, the app is the one of
 * the commit before.
 */
function decideForTag(run: Run, repository: Repository, list: readonly string[]): Decision {
  if (!RELEASE.test(run.GITHUB_REF ?? "")) return yes("the tag is not the tag of a release");
  const { id, parents } = repository.head();
  if (id !== run.GITHUB_SHA) return yes("another commit is checked out than the one of the run");
  const [before] = parents;
  if (parents.length !== 1 || before === undefined) {
    return yes(`the commit has ${parents.length} parents here, and the one of a release has one`);
  }
  const changed = repository.changedSince(before);
  if (!changed.includes(VERSION)) return yes(`the commit does not change ${VERSION}`);
  const one = changed.find((path) => !WRITTEN.includes(path) || tested(path, list));
  if (one !== undefined) return yes(`the commit of the release changes ${one}`);
  return {
    answer: "no",
    why: "the commit of the release changes the version and the changelog alone",
  };
}

/**
 * Whether the jobs run. "no" is said of two things only: the merge that GitHub made of a pull request for
 * `main`, with no file of the list among what it changes, and the tag of a release (`decideForTag`).
 * Whatever else a run is, and whatever is not as expected, is "yes".
 *
 * A list that does not have this file is no list, and ends the step: the tests that hold the list are in
 * the jobs that it would leave out.
 */
export function decide(
  run: Run,
  repository: Repository,
  list: readonly string[] = TESTED,
): Decision {
  if (!tested(ITSELF, list)) throw new Error(`the list of what is tested does not have ${ITSELF}`);
  const event = run.GITHUB_EVENT_NAME ?? "";
  if (event === "push" && isTag(run)) return decideForTag(run, repository, list);
  if (event !== "pull_request") return yes(`the run is not for a pull request (${event})`);
  if (!MERGED.test(run.GITHUB_REF ?? ""))
    return yes("the run is not for the merge of a pull request");
  const into = run.GITHUB_BASE_REF ?? "";
  if (into !== MAIN) return yes(`the pull request is for another branch than ${MAIN} (${into})`);
  const { id, parents } = repository.head();
  if (id !== run.GITHUB_SHA) return yes("another commit is checked out than the one of the run");
  const [base] = parents;
  if (parents.length !== 2 || base === undefined) {
    return yes(
      `the commit has ${parents.length} parents here, and the merge of a pull request has two`,
    );
  }
  const changed = repository.changedSince(base);
  const one = changed.find((path) => tested(path, list));
  if (one !== undefined) return yes(`the pull request changes ${one}`);
  return {
    answer: "no",
    why: `none of the ${changed.length} files that the pull request changes is one that the desktop app is tested with`,
  };
}

/** The repository in this folder, asked with git. */
export function repositoryIn(folder: string): Repository {
  const git = (...given: string[]): string =>
    execFileSync("git", given, { cwd: folder, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 });
  return {
    head() {
      const [id = "", ...parents] = git("rev-list", "--parents", "--max-count=1", "HEAD")
        .trim()
        .split(" ");
      return { id, parents };
    },
    changedSince(parent) {
      // A file that moves is a change to the folder that it leaves: without this git would name only where
      // it went. And `-z`, because git writes a name with other letters than ASCII in quotes otherwise.
      return git("diff", "--name-only", "--no-renames", "-z", parent, "HEAD")
        .split("\0")
        .filter((name) => name !== "");
    },
  };
}

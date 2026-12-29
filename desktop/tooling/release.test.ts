/**
 * What the workflow of a release and the settings of Renovate have to say, so that nothing but a release
 * of main is built beside Apple's secrets, and nothing that runs there changes without a person.
 */
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

import { describe, expect, it } from "vitest";

import { SECRETS } from "../scripts/signing.ts";

/** A file of the repository, with the ends of line that it has in the repository on every system. */
const read = (path: string): string =>
  readFileSync(new URL(`../../${path}`, import.meta.url), "utf8").replaceAll("\r\n", "\n");

const RELEASE = ".github/workflows/desktop-release.yaml";
const workflow = read(RELEASE);

/** The text of one job: from its name, two spaces in, to the next line that is as far in. */
function job(text: string, name: string): string {
  const lines = text.split("\n");
  const from = lines.indexOf(`  ${name}:`);
  if (from === -1) throw new Error(`no job ${name}`);
  const rest = lines.slice(from + 1);
  const end = rest.findIndex((line) => /^ {0,2}[^\s#]/.test(line));
  return rest.slice(0, end === -1 ? rest.length : end).join("\n");
}

/** Every `${{ … }}` of a text, without the braces. */
function expressions(text: string): string[] {
  return [...text.matchAll(/\$\{\{\s*(.*?)\s*\}\}/g)].map(([, inside]) => inside ?? "");
}

describe("the workflow of a release", () => {
  const mac = job(workflow, "mac");
  const others = ["verify", "packages", "attach"].map((name) => job(workflow, name));

  it("gives Apple's secrets to the job that signs, and to no other", () => {
    for (const other of others) {
      expect(other).not.toContain("secrets.");
      expect(other).not.toMatch(/^\s+environment:/m);
    }
    const named = expressions(workflow).filter((inside) => inside.startsWith("secrets."));
    expect(named.sort()).toEqual(
      Object.values(SECRETS)
        .map((secret) => `secrets.${secret}`)
        .sort(),
    );
  });

  it("names them as signing.ts does, each for the name that electron-builder reads", () => {
    for (const [name, secret] of Object.entries(SECRETS)) {
      // The key of App Store Connect is written to a file first, and the tool gets the path.
      const line =
        name === "APPLE_API_KEY"
          ? `KEY: \${{ secrets.${secret} }}`
          : `${name}: \${{ secrets.${secret} }}`;
      expect(mac, name).toContain(line);
    }
    expect(mac).toContain("APPLE_API_KEY: ${{ steps.key.outputs.file }}");
  });

  it("takes them from an environment of their own, in which nothing is deployed", () => {
    expect(mac).toMatch(/^ {4}environment:\n {6}name: signing\n {6}deployment: false$/m);
    // The key of the app that makes releases is in another one, and the two never meet in a job.
    const releasePlease = read(".github/workflows/release-please.yaml");
    expect(releasePlease).toMatch(/^ {6}name: release$/m);
    expect(releasePlease).not.toMatch(/^\s+name: signing$/m);
    for (const secret of Object.values(SECRETS)) {
      expect(releasePlease, secret).not.toContain(secret);
    }
    expect(workflow).not.toMatch(/^\s+name: release$/m);
  });

  it("goes on only for a push to main whose gates have passed, or when it is started by hand", () => {
    const verify = job(workflow, "verify");
    expect(verify).toContain("github.ref == 'refs/heads/main'");
    expect(verify).toContain("github.event.workflow_run.event == 'push'");
    expect(verify).toContain("github.event.workflow_run.conclusion == 'success'");
    expect(verify).toContain("github.event.workflow_run.head_branch == 'main'");
    for (const other of [mac, ...others.slice(1)]) {
      expect(other).toContain("needs: ");
      expect(other).toContain("if: needs.verify.outputs.tag != ''");
    }
  });

  it("takes nothing of the run that started it but its commit, as a value for the script", () => {
    const taken = expressions(workflow).filter((inside) => inside.includes("workflow_run"));
    expect(taken).toEqual(["github.event.workflow_run.head_sha"]);
    expect(workflow).toContain("TESTED_SHA: ${{ github.event.workflow_run.head_sha }}");
    expect(workflow).toContain("TAG: ${{ inputs.tag }}");
    // What is built is the commit that the script has checked, by its hash.
    expect(mac).toContain("ref: ${{ needs.verify.outputs.sha }}");
    expect(others[1]).toContain("ref: ${{ needs.verify.outputs.sha }}");
  });

  it("names no group that somebody outside could name too", () => {
    // A group for the whole run would be named before the script has checked anything.
    expect(workflow).not.toMatch(/^concurrency:/m);
    const groups = [...workflow.matchAll(/^\s+group: (.*)$/gm)].map(([, group]) => group);
    expect(groups).toEqual(["desktop-release-${{ needs.verify.outputs.tag }}"]);
    expect(others[2]).toContain("cancel-in-progress: false");
  });

  it("names every action by its hash, or as the one of this repository", () => {
    // Both workflows with a secret, and the action of this repository that the jobs begin with.
    const files = [
      RELEASE,
      ".github/workflows/release-please.yaml",
      ".github/actions/setup/action.yml",
    ];
    for (const file of files) {
      const used = [...read(file).matchAll(/^\s+(?:- )?uses: (\S+)/gm)].map(([, action]) => action);
      expect(used.length, file).toBeGreaterThan(1);
      for (const action of used) {
        expect(action, file).toMatch(
          /^(?:[\w-]+\/[\w./-]+@[0-9a-f]{40}|\$\/\.github\/actions\/[\w-]+)$/,
        );
      }
    }
  });
});

type Rule = Readonly<Record<string, unknown>>;

function rulesOf(config: unknown): Rule[] {
  if (typeof config !== "object" || config === null || !("packageRules" in config)) {
    throw new Error("the settings of Renovate have no rules");
  }
  const { packageRules } = config;
  if (!Array.isArray(packageRules)) throw new Error("the rules of Renovate are no list");
  return packageRules.map((rule: unknown) => {
    if (typeof rule !== "object" || rule === null) throw new Error("a rule of Renovate is nothing");
    return { ...rule };
  });
}

describe("Renovate", () => {
  // The file is written as an object of JavaScript, with comments.
  const config: unknown = runInNewContext(`(${read(".renovaterc.json5")})`);
  const rules = rulesOf(config);
  const guard = rules.findIndex(
    (rule) => Array.isArray(rule["matchFileNames"]) && rule["automerge"] === false,
  );
  const rule = rules[guard];

  it("merges nothing by itself that is under desktop/ or that the workflow of a release uses", () => {
    const local = [...workflow.matchAll(/uses: \$\/(\.github\/actions\/[\w-]+)/g)].map(
      ([, folder]) => `${folder ?? ""}/**`,
    );
    expect(local.length).toBeGreaterThan(0);
    expect(rule?.["matchFileNames"]).toEqual(["desktop/**", RELEASE, ...new Set(local)]);
    // Nothing narrows it: any kind of update, of any package, by any manager.
    expect(Object.keys(rule ?? {}).sort()).toEqual(["automerge", "description", "matchFileNames"]);
  });

  it("says so after every rule that lets something merge itself, because a later rule wins", () => {
    const merging = rules.flatMap((other, at) => (other["automerge"] === true ? [at] : []));
    expect(merging.length).toBeGreaterThan(0);
    expect(guard).toBeGreaterThan(Math.max(...merging));
  });

  it("refreshes the lock file of desktop/ in a pull request of its own", () => {
    // All lock files are one branch otherwise, and a branch merges itself only if every part of it may:
    // the refresh of web/ and of the crates would wait for a person as well.
    const split = rules.filter((other) => "additionalBranchPrefix" in other);
    expect(split).toEqual([
      {
        description: "The refresh of desktop/pnpm-lock.yaml: a pull request of its own",
        matchFileNames: ["desktop/**"],
        matchUpdateTypes: ["lockFileMaintenance"],
        additionalBranchPrefix: "desktop-",
      },
    ]);
    expect(config).toMatchObject({ lockFileMaintenance: { enabled: true, automerge: true } });
  });
});

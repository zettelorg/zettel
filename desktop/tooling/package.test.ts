import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { FUSES } from "../scripts/fuses.ts";
import { configuration, PACKAGES, packagesOf } from "../scripts/packaging.ts";
import { SEALED, unsealed } from "../scripts/sealed.ts";
import { PROGRAM } from "../src/main/cli.ts";

type Versions = Readonly<Record<string, string>>;

interface Manifest {
  readonly [part: string]: unknown;
  readonly devDependencies: Versions;
}

function versions(raw: unknown): Versions {
  if (typeof raw !== "object" || raw === null) throw new Error("no list of packages");
  const read: Record<string, string> = {};
  for (const [name, version] of Object.entries(raw)) {
    if (typeof version !== "string") throw new Error(`${name} has no version`);
    read[name] = version;
  }
  return read;
}

function manifestOf(path: string): Manifest {
  const manifest: unknown = JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8"));
  if (typeof manifest !== "object" || manifest === null || !("devDependencies" in manifest)) {
    throw new Error(`${path} is no package.json`);
  }
  return { ...manifest, devDependencies: versions(manifest.devDependencies) };
}

const desktop = manifestOf("../package.json");
const web = manifestOf("../../web/package.json");

describe("the package of the desktop app", () => {
  it("ships no package but Electron: whatever else it needs is for building it", () => {
    for (const kind of [
      "dependencies",
      "optionalDependencies",
      "peerDependencies",
      "bundledDependencies",
    ]) {
      expect(desktop[kind], kind).toBeUndefined();
    }
  });

  it("names one version of each package, and of Electron above all", () => {
    for (const [name, version] of Object.entries(desktop.devDependencies)) {
      expect(version, name).toMatch(/^(?:npm:[@a-z0-9/-]+@)?\d+\.\d+\.\d+$/);
    }
    expect(desktop.devDependencies["electron"]).toMatch(/^\d+\.\d+\.\d+$/);
  });

  it("has the versions of web/ for what both use", () => {
    const shared = Object.keys(desktop.devDependencies).filter(
      (name) => name in web.devDependencies,
    );
    // The compiler, the linter and the tests, at least.
    expect(shared).toEqual(
      expect.arrayContaining([
        "@playwright/test",
        "@typescript/native",
        "eslint",
        "typescript",
        "typescript-eslint",
        "vitest",
      ]),
    );
    for (const name of shared) {
      expect(desktop.devDependencies[name], name).toBe(web.devDependencies[name]);
    }
  });

  it("is built with the Node and the pnpm of web/", () => {
    for (const part of ["packageManager", "devEngines", "engines"]) {
      expect(desktop[part], part).toEqual(web[part]);
    }
  });

  it("has a version that says nothing: a build is told its version", () => {
    expect(desktop["version"]).toBe("0.0.0");
    expect(configuration("unsigned", "1.2.3").extraMetadata).toEqual({ version: "1.2.3" });
  });
});

describe("the packages", () => {
  it("are named as docs/desktop.md names them", () => {
    const docs = readFileSync(new URL("../../docs/desktop.md", import.meta.url), "utf8");
    for (const system of ["linux", "darwin", "win32"] as const) {
      expect(PACKAGES[system].length).toBeGreaterThan(0);
      for (const name of packagesOf(system, "<version>")) {
        expect(docs, name).toContain(`\`${name}\``);
      }
    }
    // And the page names no package that is not built.
    const named = [...docs.matchAll(/`(zettel-desktop-<version>-[^`]+)`/g)].map(([, name]) => name);
    const built = Object.keys(PACKAGES).flatMap((system) =>
      system === "linux" || system === "darwin" || system === "win32"
        ? packagesOf(system, "<version>")
        : [],
    );
    for (const name of named) {
      expect(built, name).toContain(name?.replace(/\.sha256$/, ""));
    }
  });
});

describe("what is packaged", () => {
  const packaged = configuration("unsigned", "1.2.3");

  it("is named on a desktop of Linux as the window says it is", () => {
    // The system finds the entry of a window by this name, and gives the shortcut to an app that it knows.
    expect(desktop["desktopName"]).toBe(`${PROGRAM}.desktop`);
    expect(packaged.linux?.executableName).toBe(PROGRAM);
    expect(packaged.linux?.syncDesktopName).toBe(true);
    expect(packaged.win?.executableName).toBe(PROGRAM);
    expect(packaged.linux?.desktop).toMatchObject({
      desktopActions: { Capture: { Exec: `${PROGRAM} --capture` } },
    });
  });

  // Each switch by its name and with its value, written here once more: a change in `fuses.ts` is red here.
  const SWITCHES = [
    ["runAsNode", false],
    ["enableNodeOptionsEnvironmentVariable", false],
    ["enableNodeCliInspectArguments", false],
    ["enableCookieEncryption", true],
    ["onlyLoadAppFromAsar", true],
    ["enableEmbeddedAsarIntegrityValidation", true],
    ["loadBrowserProcessSpecificV8Snapshot", false],
    ["grantFileProtocolExtraPrivileges", false],
  ] as const;

  it.each(SWITCHES)("sets the switch %s of the program to %s", (name, value) => {
    expect(packaged.electronFuses?.[name]).toBe(value);
    expect(FUSES[name]).toBe(value);
    // What the smoke holds the packaged program to.
    expect(SEALED[name]).toBe(value);
  });

  it("sets no switch but those, and leaves none of them out", () => {
    const named = SWITCHES.map(([name]) => name).toSorted();
    expect(Object.keys(packaged.electronFuses ?? {}).toSorted()).toEqual(named);
    expect(Object.keys(SEALED).toSorted()).toEqual(named);
  });

  it("finds a program whose switches are not those", () => {
    const sealed: Record<string, boolean | null> = { ...SEALED };
    expect(unsealed(sealed)).toEqual([]);
    for (const [name, value] of SWITCHES) {
      expect(unsealed({ ...sealed, [name]: !value })).toEqual([`${name} is ${String(!value)}`]);
      // A program that has no such switch, as an older Electron.
      expect(unsealed({ ...sealed, [name]: null })).toEqual([`${name} is not there`]);
    }
    const { runAsNode: _gone, ...rest } = sealed;
    expect(unsealed(rest)).toEqual(["runAsNode is not there"]);
    expect(unsealed({ ...sealed, another: true })).toEqual(["another is true"]);
  });

  it("is an archive", () => {
    expect(packaged.asar).toBe(true);
    expect(packaged.files).toEqual(["dist/**", "package.json"]);
    // The licence of this app is in every package: beside the program, and on a Mac among the resources,
    // because a file anywhere else in such an app keeps it from being signed.
    const licence = [{ from: "../LICENSE", to: "LICENSE.zettel.txt" }];
    expect(packaged.linux?.extraFiles).toEqual(licence);
    expect(packaged.win?.extraFiles).toEqual(licence);
    expect(packaged.mac?.extraResources).toEqual(licence);
    expect(packaged.mac?.extraFiles).toBeUndefined();
    expect(packaged.extraFiles).toBeUndefined();
    expect(readFileSync(new URL("../../LICENSE", import.meta.url), "utf8")).toMatch(/^MIT License/);
    expect(desktop["license"]).toBe("MIT");
  });

  it("takes the program of Electron only as the checksums in its package say it is", () => {
    const brought: unknown = JSON.parse(
      readFileSync(new URL("../node_modules/electron/checksums.json", import.meta.url), "utf8"),
    );
    const download = packaged.electronDownload;
    const sums =
      download !== null && download !== undefined && "checksums" in download
        ? download.checksums
        : {};
    expect(sums).toEqual(brought);
    // Each archive that a release is packed from, for the version that is pinned.
    const version = desktop.devDependencies["electron"] ?? "";
    for (const built of ["linux-x64", "linux-arm64", "darwin-arm64", "darwin-x64", "win32-x64"]) {
      expect(sums[`electron-v${version}-${built}.zip`], built).toMatch(/^[0-9a-f]{64}$/);
    }
    // And nothing turns the comparison off, or puts another program in its place.
    expect(Object.keys(download ?? {})).toEqual(["checksums"]);
    expect(packaged.electronDist).toBeUndefined();
  });

  it("is started with the sandbox, from an AppImage too", () => {
    expect(packaged.appImage?.executableArgs).toEqual([]);
    expect(JSON.stringify(packaged)).not.toContain("no-sandbox");
  });

  it("tells nobody that it exists, and has nothing for an updater", () => {
    expect(packaged.publish).toBeNull();
    expect(packaged.nsis?.differentialPackage).toBe(false);
    expect(packaged.dmg?.writeUpdateInfo).toBe(false);
  });

  it("is signed for a Mac by what the build has", () => {
    expect(configuration("unsigned", "1.2.3").mac).toMatchObject({
      identity: "-",
      notarize: false,
    });
    expect(configuration("signed", "1.2.3").mac).toMatchObject({
      hardenedRuntime: true,
      notarize: false,
    });
    const notarized = configuration("notarized", "1.2.3").mac;
    expect(notarized).toMatchObject({ hardenedRuntime: true, notarize: true });
    // A certificate that signs nothing ends the build, and no app goes out unsigned in its name.
    expect(notarized).toMatchObject({ forceCodeSigning: true });
    expect(configuration("signed", "1.2.3").mac).toMatchObject({ forceCodeSigning: true });
    expect(configuration("unsigned", "1.2.3").mac).not.toHaveProperty("forceCodeSigning");
    // With a certificate the identity is the one of the certificate, and not nobody.
    expect(notarized).not.toHaveProperty("identity");
  });
});

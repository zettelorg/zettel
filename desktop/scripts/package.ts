/**
 * Packages the app for the system this runs on, from what `scripts/build.ts` made: AppImage and `.deb`
 * for Linux, `.dmg` for macOS, an installer for Windows. Beside each package it writes its SHA-256.
 */
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { basename } from "node:path";

import { Arch, build, Platform } from "electron-builder";

import { configuration, packagesOf } from "./packaging.ts";
import { askedOn, emptyOnes, isRefused, levelOf, noticeFor, refusal } from "./signing.ts";
import { DESKTOP, system, version } from "./steps.ts";

const PACKAGES = /\.(?:AppImage|deb|dmg|exe)$/;

function targets(): Map<Platform, Map<Arch, string[]>> {
  switch (system()) {
    case "linux":
      return Platform.LINUX.createTarget(["AppImage", "deb"], Arch.x64, Arch.arm64);
    case "darwin":
      return Platform.MAC.createTarget(["dmg"], Arch.arm64, Arch.x64);
    case "win32":
      return Platform.WINDOWS.createTarget(["nsis"], Arch.x64);
  }
}

/** Writes `<package>.sha256` as `sha256sum` does, so that `sha256sum --check` reads it. */
async function writeChecksum(path: string): Promise<void> {
  const sum = createHash("sha256")
    .update(await readFile(path))
    .digest("hex");
  await writeFile(`${path}.sha256`, `${sum}  ${basename(path)}\n`);
  process.stdout.write(`${sum}  ${basename(path)}\n`);
}

const asked = askedOn(process.platform, process.env, version());
// Some of the secrets and not the others, or none for the release of an app that is signed: nothing is
// built, so that no release goes out as less than it was meant to be while its run looks well.
if (isRefused(asked)) {
  const words = refusal(asked);
  // GitHub shows a line of this form on the page of the run.
  if (process.env["GITHUB_ACTIONS"] === "true")
    process.stdout.write(`::error title=macOS::${words}\n`);
  throw new Error(words);
}
// A secret that is not set comes as an empty value, which electron-builder would read as set.
for (const name of emptyOnes(process.env)) {
  Reflect.deleteProperty(process.env, name);
}
const signing = asked.kind;
// In a pull request electron-builder signs nothing unless it is told to, not even as nobody (`-`), and the
// app that is tried there would not be the one that a release without a certificate has. No secret is used
// for that signature.
if (process.platform === "darwin" && signing === "unsigned") {
  process.env["CSC_FOR_PULL_REQUEST"] = "true";
}
const made = await build({
  projectDir: DESKTOP,
  targets: targets(),
  config: configuration(asked, version()),
  publish: "never",
});
const packages = made.filter((candidate) => PACKAGES.test(candidate));
// A file for an updater, or anything else that the build writes beside a package, would go to a release
// with it, where a file without a checksum is refused, and all of the packages with it.
const others = made.filter((candidate) => !PACKAGES.test(candidate));
if (others.length > 0) {
  throw new Error(`the build also made ${others.map((path) => basename(path)).join(", ")}`);
}
// Each package that people are told of, and no other: a name that changes would be a link that is dead.
const names = packages.map((path) => basename(path)).sort();
const wanted = packagesOf(system(), version()).sort();
if (names.join() !== wanted.join()) {
  throw new Error(`the packages are ${names.join(", ")}, and not ${wanted.join(", ")}`);
}
for (const path of packages) {
  await writeChecksum(path);
}
if (process.platform === "darwin") {
  // GitHub shows a line of this form on the page of the run.
  const level = levelOf(signing);
  const mark = process.env["GITHUB_ACTIONS"] === "true" ? `::${level} title=macOS::` : `${level}: `;
  process.stdout.write(`${mark}${noticeFor(signing)}\n`);
}

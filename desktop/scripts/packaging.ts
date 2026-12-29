/**
 * What a package of the app is: its names, what is in it, and how it is signed. `package.ts` hands this to
 * electron-builder; `tooling/package.test.ts` reads it.
 */
import type { Configuration } from "electron-builder";

import { APP_ID, CAPTURE, PROGRAM } from "../src/main/cli.ts";

import { electronChecksums } from "./checksums.ts";
import { FUSES } from "./fuses.ts";
import type { Build } from "./signing.ts";

/** The name of every package: `zettel-desktop-1.2.3-linux-arm64.deb` and the like. */
const NAMED = `${PROGRAM}-\${version}-\${os}-\${arch}`;

/**
 * How the name of each package ends, by the system that builds it. electron-builder names the processor
 * as each kind of package does, so it is `x86_64` for one and `amd64` for another. docs/desktop.md has
 * the same names.
 */
export const PACKAGES = {
  linux: ["linux-x86_64.AppImage", "linux-amd64.deb", "linux-arm64.AppImage", "linux-arm64.deb"],
  darwin: ["mac-arm64.dmg", "mac-x64.dmg"],
  win32: ["win-x64-setup.exe"],
} as const;

/** The names of the packages of one version, for one system. */
export function packagesOf(system: keyof typeof PACKAGES, version: string): string[] {
  return PACKAGES[system].map((ending) => `${PROGRAM}-${version}-${ending}`);
}

/** The licence of this app, beside the ones of Electron and of Chromium that every package has. */
const LICENCE = { from: "../LICENSE", to: "LICENSE.zettel.txt" };

/** What signing means for electron-builder. */
function macSigning(build: Build): NonNullable<Configuration["mac"]> {
  switch (build.kind) {
    // `-` signs as nobody. Without it a Mac with Apple's own processor does not start the app at all.
    case "unsigned":
      return { identity: "-", hardenedRuntime: false, notarize: false };
    // A certificate that signs nothing, as one that has run out, ends the build. Without this
    // electron-builder only warns, and a release would get an app that nobody signed. And it signs with a
    // certificate of this name only: with another one in the keychain it finds none.
    case "signed":
      return {
        identity: build.as.name,
        forceCodeSigning: true,
        hardenedRuntime: true,
        notarize: false,
      };
    case "notarized":
      return {
        identity: build.as.name,
        forceCodeSigning: true,
        hardenedRuntime: true,
        notarize: true,
      };
  }
}

export function configuration(build: Build, version: string): Configuration {
  return {
    appId: APP_ID,
    copyright: "Copyright (c) The Zettel authors",
    directories: { output: "release", buildResources: "build" },
    files: ["dist/**", "package.json"],
    // The version of the build, in the place of the one in package.json, which says nothing.
    extraMetadata: { version },
    asar: true,
    electronFuses: FUSES,
    // electron-builder fetches the program of Electron for every processor that it packs for. Without these
    // it would compare each archive with a list of checksums from the place that the archive came from.
    electronDownload: { checksums: electronChecksums() },
    // The app does not update itself, so nothing is written for an updater.
    publish: null,
    npmRebuild: false,
    artifactName: `${NAMED}.\${ext}`,
    linux: {
      executableName: PROGRAM,
      extraFiles: [LICENCE],
      // The installed file is `zettel-desktop.desktop`, as `desktopName` in package.json says. The system
      // finds the window's entry by that name, and gives the shortcut to an app that it knows.
      syncDesktopName: true,
      icon: "build/icons",
      category: "Office",
      synopsis: "A window for the notes on your own server",
      maintainer: "The Zettel authors <zettelorg@users.noreply.github.com>",
      vendor: "The Zettel authors",
      desktop: {
        entry: { Name: "Zettel", Keywords: "notes;wiki;", Actions: "Capture;" },
        desktopActions: {
          Capture: { Name: "Quick capture", Exec: `${PROGRAM} ${CAPTURE}` },
        },
      },
    },
    // No `--no-sandbox` in the entry of the AppImage, which is what electron-builder writes there by itself.
    appImage: { executableArgs: [] },
    mac: {
      // In an app of Apple's a file beside the folders of the app is taken for code that nobody has signed,
      // and the app cannot be signed then, not even as nobody. So here the licence is among the resources.
      extraResources: [LICENCE],
      icon: "build/icon.icns",
      category: "public.app-category.productivity",
      gatekeeperAssess: false,
      ...macSigning(build),
    },
    // Nothing for an updater beside the `.dmg` either (a `.blockmap`): a release takes packages and their
    // checksums, and refuses whatever else has their name.
    dmg: { sign: false, writeUpdateInfo: false },
    win: { icon: "build/icon.ico", executableName: PROGRAM, extraFiles: [LICENCE] },
    nsis: { artifactName: `${NAMED}-setup.\${ext}`, differentialPackage: false },
  };
}

/**
 * `pnpm test:app` and `pnpm package`: builds the app, and starts it once to see that it works.
 *
 *   node scripts/run.ts app       the app as it is built, driven by the tests of `e2e/`
 *   node scripts/run.ts package   the packages for this system, and the app as one of them installs it
 *   node scripts/run.ts server    the app as it is built, against a real server (`e2e/server/`), which
 *                                 `mise run test:desktop:server` starts beside it
 *
 * Whatever this starts opens windows, asks the system for a shortcut and shows an icon in the tray. So on
 * Linux all of it happens in a container, with a screen of its own that nobody sees (`e2e/Dockerfile`): the
 * desktop of whoever runs this is never touched. On macOS and on Windows there is no such container, and
 * this is for the machines of CI, whose screens are nobody's. `--here` says that this machine is one of
 * those; it is how the container runs this script, too.
 */
import { mkdir, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { PROGRAM } from "../src/main/cli.ts";

import type { PACKAGES } from "./packaging.ts";
import { withoutSecrets } from "./signing.ts";
import { DESKTOP, must, ROOT, run, script, system, version } from "./steps.ts";

const WHAT = ["app", "package", "server"] as const;
type What = (typeof WHAT)[number];
/** What this script runs in a container that it starts itself. */
type Contained = Exclude<What, "server">;

/** The stage of `e2e/Dockerfile` for each, and the name of its image on this machine. */
const IMAGES = {
  app: { target: "app", name: "zettel-desktop:test" },
  package: { target: "packaged", name: "zettel-desktop:packaged" },
} as const satisfies Record<Contained, { target: string; name: string }>;

/** Where the `.deb` puts the program, in the image that has it installed. */
const INSTALLED_ON_LINUX = "/opt/Zettel/zettel-desktop";
/** The user of the image that is not root. Chromium does not run as root with its sandbox. */
const USER = "pwuser";

/**
 * Starts something that opens windows. On Linux it gets a screen that exists in memory only, and if this
 * runs as root, which is what a container does, it is started as the other user.
 */
function onScreen(program: string, given: readonly string[]): Promise<string> {
  // What signs a package is for the step that packages, and for nothing that runs the app.
  const env = withoutSecrets(process.env);
  if (process.platform !== "linux") return must(program, given, { env });
  const screen = ["xvfb-run", "--auto-servernum", program, ...given];
  if (process.getuid?.() !== 0) return must("xvfb-run", screen.slice(1), { env });
  return must("runuser", ["--user", USER, "--", ...screen], {
    env: { ...env, HOME: `/home/${USER}` },
  });
}

/** Builds the app and drives it with the tests of one folder. */
async function drive(config: string): Promise<void> {
  await script("electron");
  await script("build");
  const playwright = join(DESKTOP, "node_modules/@playwright/test/cli.js");
  await onScreen(process.execPath, [playwright, "test", "--config", config]);
}

/** How the name of a package ends, as the build names them. */
type Ending = (typeof PACKAGES)[keyof typeof PACKAGES][number];

/** The package of this build with this ending. `release/` may hold those of an earlier version as well. */
async function packageNamed(ends: Ending): Promise<string> {
  const name = `${PROGRAM}-${version()}-${ends}`;
  if (!(await readdir(join(DESKTOP, "release"))).includes(name)) {
    throw new Error(`release/ has no ${name}`);
  }
  return join(DESKTOP, "release", name);
}

/**
 * Opens a `.dmg` at a folder, and looks whether the signature of the app in it holds, be it that of
 * nobody: a Mac starts no app whose signature is broken.
 */
async function opened(image: "mac-arm64.dmg" | "mac-x64.dmg", volume: string): Promise<void> {
  await mkdir(volume);
  const file = await packageNamed(image);
  await must("hdiutil", ["attach", "-nobrowse", "-readonly", "-mountpoint", volume, file]);
  await must("codesign", ["--verify", "--deep", "--strict", join(volume, "Zettel.app")]);
}

/** Installs the package as a person would, and says where its program is. */
async function install(): Promise<{ program: string; remove: () => Promise<void> }> {
  const folder = await mkdtemp(join(tmpdir(), "zettel-desktop-installed-"));
  switch (system()) {
    case "darwin": {
      const [ours, other] =
        process.arch === "arm64"
          ? (["mac-arm64.dmg", "mac-x64.dmg"] as const)
          : (["mac-x64.dmg", "mac-arm64.dmg"] as const);
      // The one for the other kind of Mac cannot be started here. Its signature can be looked at.
      const beside = join(folder, "other");
      await opened(other, beside);
      await must("hdiutil", ["detach", beside, "-force"]);
      const volume = join(folder, "volume");
      await opened(ours, volume);
      return {
        program: join(volume, "Zettel.app/Contents/MacOS/Zettel"),
        remove: async () => {
          await must("hdiutil", ["detach", volume, "-force"]);
        },
      };
    }
    case "win32": {
      const to = join(folder, "Zettel");
      // `/S` asks nothing, and `/D=` says where to, which has to come last.
      await must(await packageNamed("win-x64-setup.exe"), ["/S", `/D=${to}`]);
      return { program: join(to, "zettel-desktop.exe"), remove: () => Promise.resolve() };
    }
    case "linux":
      return { program: INSTALLED_ON_LINUX, remove: () => Promise.resolve() };
  }
}

async function tryPackage(): Promise<void> {
  // The image for Linux has the packages in it already, and one of them installed.
  if (process.platform !== "linux") {
    // What signs is for the step that packages alone.
    await script("build", [], { env: withoutSecrets(process.env) });
    await script("package");
  }
  const { program, remove } = await install();
  try {
    await onScreen(process.execPath, [join(DESKTOP, "scripts/smoke.ts"), program]);
  } finally {
    await remove();
  }
}

const HERE = {
  app: () => drive("e2e/playwright.config.ts"),
  package: tryPackage,
  server: () => drive("e2e/server/playwright.config.ts"),
} as const satisfies Record<What, () => Promise<void>>;

/** Builds the image, and runs this script in a container of it. */
async function inContainer(what: Contained): Promise<void> {
  const { target, name } = IMAGES[what];
  const file = join(DESKTOP, "e2e/Dockerfile");
  const built = ["--build-arg", `ZETTEL_VERSION=${version()}`];
  await must("docker", [
    "build",
    "--file",
    file,
    "--target",
    target,
    ...built,
    "--tag",
    name,
    ROOT,
  ]);
  // The sandbox of Chromium makes namespaces of its own, which a container may not do without this.
  const how = ["--init", "--cap-add=SYS_ADMIN", "--shm-size=1g"];
  const container = (
    await must("docker", ["create", ...how, name, "node", "scripts/run.ts", what, "--here"], {
      quiet: true,
    })
  ).trim();
  try {
    const { code } = await run("docker", ["start", "--attach", container]);
    if (what === "package") {
      await mkdir(join(DESKTOP, "release"), { recursive: true });
      await must("docker", [
        "cp",
        `${container}:/repo/desktop/release/.`,
        join(DESKTOP, "release"),
      ]);
    }
    if (code !== 0 && what === "app") {
      // What the tests kept of what failed, out of the container that is about to go.
      const kept = join(DESKTOP, "test-results");
      await rm(kept, { recursive: true, force: true });
      await run("docker", ["cp", `${container}:/repo/desktop/test-results`, kept]);
    }
    if (code !== 0) throw new Error(`the container ended with ${String(code)}`);
  } finally {
    await must("docker", ["rm", "--force", "--volumes", container], { quiet: true });
  }
}

const [asked, where] = process.argv.slice(2);
const what = WHAT.find((candidate) => candidate === asked);
if (what === undefined) throw new Error(`say what to run: ${WHAT.join(" or ")}`);
// A machine of CI that is not Linux has a screen that is nobody's, and no container for this.
const here = where === "--here" || (process.platform !== "linux" && process.env["CI"] === "true");
if (here) {
  await HERE[what]();
  process.stdout.write(`${what}: as it has to be\n`);
} else if (what === "server") {
  throw new Error("this needs a server beside it: mise run test:desktop:server starts both");
} else if (process.platform === "linux") {
  await inContainer(what);
} else {
  throw new Error(
    `this opens windows and takes a shortcut on the desktop it runs on. On a machine whose screen is nobody's, say so: node scripts/run.ts ${what} --here`,
  );
}

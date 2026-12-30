/** Where the program begins. */
import { app } from "electron";

import { tellRefusal } from "./asking.ts";
import { APP_ID, refusedSwitches, startHandedOver, startOf, type Start } from "./cli.ts";
import { guard, refuseCertificatesOfOthers } from "./guard.ts";
import { listenToPages, listenToPicker } from "./ipc.ts";
import { showContextMenu } from "./menus.ts";
import { declareScheme } from "./pages.ts";
import { pickerOf } from "./picking.ts";
import { complain, safely } from "./safely.ts";
import { fetchNoDictionary } from "./sessions.ts";
import { Shell } from "./shell.ts";

/** A start that this program refuses ends with this, so that whoever started it can tell. */
const REFUSED = 2;

/**
 * Says why, and ends. Whoever started the app from a terminal reads it there. A packaged app is started
 * from a launcher, where nobody reads that, so it also shows a window with the same words.
 */
function refuse(switches: readonly string[]): void {
  const said = `Zettel does not start with ${switches.map((name) => `--${name}`).join(", ")}: it takes away what keeps a page of a server from this computer.`;
  process.stderr.write(`${said}\n`);
  if (!app.isPackaged) {
    app.exit(REFUSED);
    return;
  }
  app
    .whenReady()
    .then(() => {
      tellRefusal(said);
    })
    .finally(() => {
      app.exit(REFUSED);
    })
    .catch(() => undefined);
}

function run(first: Start): void {
  // Every page of every window runs in the sandbox of the browser, whatever a window is made with.
  app.enableSandbox();
  process.on("uncaughtException", (error) => {
    complain("an error that nothing caught", error);
  });
  process.on("unhandledRejection", (error) => {
    complain("a failure that nothing caught", error);
  });

  // Windows shows a notification for the app that is known by this name, which is the one that the
  // installer gave the entry of the app in the menu.
  if (process.platform === "win32") app.setAppUserModelId(APP_ID);
  declareScheme();
  fetchNoDictionary();
  let shell: Shell | null = null;
  app.on("web-contents-created", (_event, contents) => {
    guard(contents, {
      lost: (window) => shell?.lost(window),
      astray: (window) => shell?.astray(window),
      signIn: (window, request) => shell?.signIns.begin(window, request),
      noSignIn: (window) => shell?.signIns.stop(window),
    });
    contents.on(
      "context-menu",
      safely("the context menu", (_menu, params) => {
        showContextMenu(contents, params);
      }),
    );
  });
  refuseCertificatesOfOthers();
  app.on(
    "second-instance",
    safely("a second start", (_event, _argv, _folder, handed) => {
      const asked = startHandedOver(handed);
      if (asked === "capture") shell?.capture();
      else shell?.show();
    }),
  );
  // The app stays in the tray when its window is gone.
  app.on("window-all-closed", () => undefined);
  app.on("before-quit", () => shell?.ending());
  app.on(
    "activate",
    safely("being called up", () => shell?.show()),
  );
  app
    .whenReady()
    .then(() => {
      shell = new Shell();
      listenToPages(shell);
      listenToPicker(pickerOf(shell));
      shell.begin(first);
    })
    .catch((error: unknown) => {
      complain("the app could not start", error);
      app.exit(1);
    });
}

function main(): void {
  const first = startOf(process.argv.slice(1));
  if (first === "version") {
    process.stdout.write(`${app.getVersion()}\n`);
    app.exit(0);
    return;
  }
  const refused = refusedSwitches((name) => app.commandLine.hasSwitch(name), app.isPackaged);
  if (refused.length > 0) {
    refuse(refused);
    return;
  }
  // One app at a time: a second start hands over what it was asked for, and ends.
  if (!app.requestSingleInstanceLock({ start: first })) {
    app.exit(0);
    return;
  }
  run(first);
}

main();

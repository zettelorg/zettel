/**
 * The switches that are set in the program of Electron when the app is packaged ("fuses"). They cannot be
 * changed by whoever starts the app, which is the point of them.
 */
import { FuseState, FuseV1Options, getCurrentFuseWire } from "@electron/fuses";
import type { Configuration } from "electron-builder";

export const FUSES = {
  // The program is this app and not a Node that runs whatever file it is given.
  runAsNode: false,
  enableNodeOptionsEnvironmentVariable: false,
  enableNodeCliInspectArguments: false,
  // The cookies of a server are on the disk under a key of the system, where it has one.
  enableCookieEncryption: true,
  // The code of the app is the archive that was packaged, and nothing that lies beside it.
  onlyLoadAppFromAsar: true,
  enableEmbeddedAsarIntegrityValidation: true,
  loadBrowserProcessSpecificV8Snapshot: false,
  // The screen that chooses a server is a file, and gets no more for that than a page of the web.
  grantFileProtocolExtraPrivileges: false,
} as const satisfies NonNullable<Configuration["electronFuses"]>;

export type Fuse = keyof typeof FUSES;

const WIRE = {
  runAsNode: FuseV1Options.RunAsNode,
  enableNodeOptionsEnvironmentVariable: FuseV1Options.EnableNodeOptionsEnvironmentVariable,
  enableNodeCliInspectArguments: FuseV1Options.EnableNodeCliInspectArguments,
  enableCookieEncryption: FuseV1Options.EnableCookieEncryption,
  onlyLoadAppFromAsar: FuseV1Options.OnlyLoadAppFromAsar,
  enableEmbeddedAsarIntegrityValidation: FuseV1Options.EnableEmbeddedAsarIntegrityValidation,
  loadBrowserProcessSpecificV8Snapshot: FuseV1Options.LoadBrowserProcessSpecificV8Snapshot,
  grantFileProtocolExtraPrivileges: FuseV1Options.GrantFileProtocolExtraPrivileges,
} as const satisfies Record<Fuse, FuseV1Options>;

/** The switches as they are in a program on the disk. `null`: the program has no such switch. */
export async function fusesOf(program: string): Promise<Record<Fuse, boolean | null>> {
  const wire = await getCurrentFuseWire(program);
  const read = (fuse: Fuse): boolean | null => {
    const state = wire[WIRE[fuse]];
    if (state === FuseState.ENABLE) return true;
    return state === FuseState.DISABLE ? false : null;
  };
  return {
    runAsNode: read("runAsNode"),
    enableNodeOptionsEnvironmentVariable: read("enableNodeOptionsEnvironmentVariable"),
    enableNodeCliInspectArguments: read("enableNodeCliInspectArguments"),
    enableCookieEncryption: read("enableCookieEncryption"),
    onlyLoadAppFromAsar: read("onlyLoadAppFromAsar"),
    enableEmbeddedAsarIntegrityValidation: read("enableEmbeddedAsarIntegrityValidation"),
    loadBrowserProcessSpecificV8Snapshot: read("loadBrowserProcessSpecificV8Snapshot"),
    grantFileProtocolExtraPrivileges: read("grantFileProtocolExtraPrivileges"),
  };
}

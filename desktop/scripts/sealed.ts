/**
 * What the program of a packaged app says of each of its switches. It is written down a second time here,
 * apart from the list that sets them (`fuses.ts`), so that a change to one of the two is a difference: the
 * tests hold what is set to this list, and `smoke.ts` holds the program that was packaged to it.
 */
export const SEALED = {
  runAsNode: false,
  enableNodeOptionsEnvironmentVariable: false,
  enableNodeCliInspectArguments: false,
  enableCookieEncryption: true,
  onlyLoadAppFromAsar: true,
  enableEmbeddedAsarIntegrityValidation: true,
  loadBrowserProcessSpecificV8Snapshot: false,
  grantFileProtocolExtraPrivileges: false,
} as const;

/** The switches of `read` that are not as this list has them, each with what it is instead. */
export function unsealed(read: Readonly<Record<string, boolean | null>>): string[] {
  const names = new Set([...Object.keys(SEALED), ...Object.keys(read)]);
  const wanted: Readonly<Record<string, boolean>> = SEALED;
  return [...names]
    .filter((name) => read[name] === undefined || read[name] !== wanted[name])
    .map((name) => `${name} is ${String(read[name] ?? "not there")}`);
}

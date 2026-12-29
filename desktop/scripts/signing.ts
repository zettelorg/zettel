/**
 * How the app for macOS is signed. It is decided by what the environment holds, and by nothing else: a
 * build without Apple's secrets is not a failure, and says what it is.
 */

/** The names that electron-builder reads. The workflow of a release fills them from its secrets. */
export const CERTIFICATE = ["CSC_LINK", "CSC_KEY_PASSWORD"] as const;
export const NOTARY = ["APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER"] as const;

export type Signing =
  /** Signed with a Developer ID, and Apple has looked at it: it opens like any other app. */
  | "notarized"
  /** Signed with a Developer ID only. macOS still asks before it opens the app for the first time. */
  | "signed"
  /** Signed by nobody ("ad hoc"), which is what a Mac with Apple's own processor needs to run it at all. */
  | "unsigned";

type Environment = Readonly<Record<string, string | undefined>>;

const has = (env: Environment, names: readonly string[]): boolean =>
  names.every((name) => (env[name] ?? "") !== "");

export function signingFrom(env: Environment): Signing {
  if (!has(env, CERTIFICATE)) return "unsigned";
  return has(env, NOTARY) ? "notarized" : "signed";
}

/**
 * The environment without what signs. Only the step that packages needs those: the app that is started
 * afterwards to see whether it works gets none of them.
 */
export function withoutSecrets<Value>(env: Readonly<Record<string, Value>>): Record<string, Value> {
  const secret: readonly string[] = [...CERTIFICATE, ...NOTARY];
  return Object.fromEntries(Object.entries(env).filter(([name]) => !secret.includes(name)));
}

/** What to tell whoever reads the log of a build: which of the three it was. */
export function noticeFor(signing: Signing): string {
  switch (signing) {
    case "notarized":
      return "The app for macOS is signed and notarized.";
    case "signed":
      return "The app for macOS is signed but not notarized: the secrets of App Store Connect are not set. macOS asks before it opens it for the first time.";
    case "unsigned":
      return "The app for macOS is not signed: the certificate is not set. macOS refuses it until its owner allows it in the system's settings (docs/desktop.md).";
  }
}

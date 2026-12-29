/**
 * How the app for macOS is signed. It is decided by what the environment holds, and by nothing else: a
 * build without Apple's secrets is not a failure, and says what it is. A build with some of them is one.
 */

/**
 * The names that electron-builder reads, and beside each the secret of the workflow of a release that fills
 * it (`.github/workflows/desktop-release.yaml`, which `tooling/release.test.ts` compares with this).
 */
export const SECRETS = {
  CSC_LINK: "MACOS_CERTIFICATE",
  CSC_KEY_PASSWORD: "MACOS_CERTIFICATE_PASSWORD",
  APPLE_API_KEY: "APP_STORE_CONNECT_KEY",
  APPLE_API_KEY_ID: "APP_STORE_CONNECT_KEY_ID",
  APPLE_API_ISSUER: "APP_STORE_CONNECT_ISSUER_ID",
} as const;

type Name = keyof typeof SECRETS;
export type Secret = (typeof SECRETS)[Name];

export const CERTIFICATE = ["CSC_LINK", "CSC_KEY_PASSWORD"] as const satisfies readonly Name[];
export const NOTARY = [
  "APPLE_API_KEY",
  "APPLE_API_KEY_ID",
  "APPLE_API_ISSUER",
] as const satisfies readonly Name[];

export type Signing =
  /** Signed with a Developer ID, and Apple has looked at it: it opens like any other app. */
  | "notarized"
  /** Signed with a Developer ID only. macOS still asks before it opens the app for the first time. */
  | "signed"
  /** Signed by nobody ("ad hoc"), which is what a Mac with Apple's own processor needs to run it at all. */
  | "unsigned";

/** What the environment asks for: one of the three, or nothing that can be built, with what is not there. */
export type Asked =
  | { readonly kind: Signing }
  | { readonly kind: "incomplete"; readonly missing: readonly Secret[] };

type Environment = Readonly<Record<string, string | undefined>>;

/** How many of a group of names are set. A secret that is not set is empty in a workflow. */
type Share = "all" | "none" | "some";

function share(env: Environment, names: readonly Name[]): Share {
  const set = names.filter((name) => (env[name] ?? "") !== "").length;
  if (set === 0) return "none";
  return set === names.length ? "all" : "some";
}

function without(env: Environment, names: readonly Name[]): Asked {
  const missing = names.filter((name) => (env[name] ?? "") === "").map((name) => SECRETS[name]);
  return { kind: "incomplete", missing };
}

/**
 * The one place that decides. Nothing set: unsigned. The certificate alone: signed. All five: notarized.
 * Anything else was meant to be one of the last two and is not, as when a secret was renamed or deleted,
 * and a release must not go out unsigned for that with a run that looks well.
 */
export function signingFrom(env: Environment): Asked {
  const asked = `${share(env, CERTIFICATE)} certificate, ${share(env, NOTARY)} notary` as const;
  switch (asked) {
    case "none certificate, none notary":
      return { kind: "unsigned" };
    case "all certificate, none notary":
      return { kind: "signed" };
    case "all certificate, all notary":
      return { kind: "notarized" };
    case "some certificate, none notary":
      return without(env, CERTIFICATE);
    case "none certificate, some notary":
    case "none certificate, all notary":
    case "some certificate, some notary":
    case "some certificate, all notary":
    case "all certificate, some notary":
      return without(env, [...CERTIFICATE, ...NOTARY]);
  }
}

/** What a build says before it ends without having built anything. */
export function incomplete(missing: readonly Secret[]): string {
  return `The app for macOS cannot be signed: some of Apple's secrets are set, and not ${missing.join(", ")}. Set them, or take away all five to build it unsigned (docs/ci.md).`;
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
      return "The app for macOS is signed but NOT NOTARIZED: the secrets of App Store Connect are not set. macOS asks before it opens it for the first time.";
    case "unsigned":
      return "The app for macOS is not signed: the certificate is not set. macOS refuses it until its owner allows it in the system's settings (docs/desktop.md).";
  }
}

/** How loud that is on the page of a run: a release that was meant to be notarized and is not is a warning. */
export function levelOf(signing: Signing): "notice" | "warning" {
  switch (signing) {
    case "notarized":
    case "unsigned":
      return "notice";
    case "signed":
      return "warning";
  }
}

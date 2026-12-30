/**
 * How the app for macOS is signed. It is decided by what the environment holds and by who is named as the
 * one that signs, and by nothing else: a build without Apple's secrets is not a failure, and says what it
 * is. A build with some of them is one, and so is the release of an app that has been signed before.
 */

/** A name as the keychain shows it behind "Developer ID Application: ": whose it is, and the team of ten. */
const A_SIGNER = /^[^:()]+ \([0-9A-Z]{10}\)$/;

/**
 * One who signs: the name of a Developer ID certificate without its kind in front, with the team in
 * brackets, such as "Example Person (ABCDE12345)". There is none of another form: only `read` makes one,
 * so a build is never told to sign as something that no certificate is called.
 */
export class Signer {
  readonly name: string;

  private constructor(name: string) {
    this.name = name;
  }

  /** The signer of this name, or null for what is no such name. */
  static read(name: string): Signer | null {
    return A_SIGNER.test(name) ? new Signer(name) : null;
  }

  /** The same for a name that is written in the code: a wrong one ends whatever program has it. */
  static named(name: string): Signer {
    const signer = Signer.read(name);
    if (signer === null) throw new Error(`"${name}" is not the name of a Developer ID certificate`);
    return signer;
  }
}

/**
 * Who signs the app for macOS, `Signer.named("…")`, or null as long as there is no certificate. It is no
 * secret: every signed app shows it, and docs/desktop.md names it (`tooling/package.test.ts` compares the
 * two).
 *
 * It is also how a build knows that the app has been signed before, without a secret of its own. A build
 * signs as the one who is named here or not at all (`signingFrom`, and `identity` in `packaging.ts`), so no
 * release is signed before main has this line. From then on every commit of main has it, and the release of
 * a version that finds none of the secrets fails, as when the environment that holds them was renamed.
 */
export const SIGNER: Signer | null = null;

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

/** A build that can be made: one of the three, and for the two that sign, as whom. */
export type Build =
  | { readonly kind: "unsigned" }
  | { readonly kind: "signed" | "notarized"; readonly as: Signer };

/** Nothing that can be built, and why. */
export type Refused =
  /** Some of the secrets are set, and not these. */
  | { readonly kind: "incomplete"; readonly missing: readonly Secret[] }
  /** A certificate is set, and nobody is named who signs. */
  | { readonly kind: "unnamed" }
  /** The release of an app that is signed as somebody, and no secret is set to sign it with. */
  | { readonly kind: "unsigned release"; readonly as: Signer };

/** What the environment asks for. */
export type Asked = Build | Refused;

/** What a build is for, beside its environment. */
export interface Wanted {
  /** Who signs, as main names them: `SIGNER`. */
  readonly signer: Signer | null;
  /** Whether this is the build of a release, which is one that has the version of a release. */
  readonly release: boolean;
}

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
 * Takes the names of electron-builder that are there and empty out of an environment, and nothing else.
 * A workflow gives a secret that is not set as an empty value, and that is no secret here (`share`).
 * electron-builder reads a name that is there as set, however empty: an empty `CSC_LINK` is to it the
 * path of a certificate, which is the folder it runs in, and the build ends. So whoever builds does this
 * first (`package.ts`), and the builder sees what was decided about.
 */
export function dropEmpty(env: Record<string, string | undefined>): void {
  for (const name of [...CERTIFICATE, ...NOTARY]) {
    if (env[name] === "") Reflect.deleteProperty(env, name);
  }
}

/** With no secret at all: unsigned, but for the release of an app that somebody signs. */
function unsigned({ signer, release }: Wanted): Asked {
  return signer !== null && release
    ? { kind: "unsigned release", as: signer }
    : { kind: "unsigned" };
}

/** With a certificate: signed as the one who is named, and by nobody else. */
function signed(kind: "signed" | "notarized", { signer }: Wanted): Asked {
  return signer === null ? { kind: "unnamed" } : { kind, as: signer };
}

/**
 * The one place that decides. Nothing set: unsigned. The certificate alone: signed. All five: notarized.
 * Anything else was meant to be one of the last two and is not, as when a secret was renamed or deleted,
 * and a release must not go out unsigned for that with a run that looks well. The same when all five are
 * gone at once: that is unsigned only where nobody signs, or where no release is built.
 */
export function signingFrom(env: Environment, wanted: Wanted): Asked {
  const asked = `${share(env, CERTIFICATE)} certificate, ${share(env, NOTARY)} notary` as const;
  switch (asked) {
    case "none certificate, none notary":
      return unsigned(wanted);
    case "all certificate, none notary":
      return signed("signed", wanted);
    case "all certificate, all notary":
      return signed("notarized", wanted);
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

/** Whether a version is the one of a release: three numbers and nothing behind them, as its tag is. */
export function isRelease(version: string): boolean {
  return /^\d+\.\d+\.\d+$/.test(version);
}

/**
 * What the build of this version is asked to be on this system. Only a Mac signs anything, and a build is
 * the one of a release by its version: the packages of a release are named by it, so a release cannot be
 * built under another.
 */
export function askedOn(
  platform: string,
  env: Environment,
  version: string,
  signer: Signer | null = SIGNER,
): Asked {
  if (platform !== "darwin") return { kind: "unsigned" };
  return signingFrom(env, { signer, release: isRelease(version) });
}

/** What a build says before it ends without having built anything. */
export function refusal(refused: Refused): string {
  switch (refused.kind) {
    case "incomplete":
      return `The app for macOS cannot be signed: some of Apple's secrets are set, and not ${refused.missing.join(", ")}. Set them, or take away all five to build it unsigned (docs/ci.md).`;
    case "unnamed":
      return "The app for macOS is not signed: the certificate is set, and nobody is named who signs. A build signs as the one that SIGNER names in desktop/scripts/signing.ts, or not at all: put the name of the certificate there first (docs/ci.md).";
    case "unsigned release":
      return `This release of the app for macOS is not built: the app is signed as ${refused.as.name}, and none of Apple's secrets is set. Look at the environment "signing" and its five secrets (docs/ci.md). Only a commit that takes the name out of SIGNER in desktop/scripts/signing.ts makes the app one that nobody signs again.`;
  }
}

/** Whether what was asked for is nothing that can be built. */
export function isRefused(asked: Asked): asked is Refused {
  switch (asked.kind) {
    case "incomplete":
    case "unnamed":
    case "unsigned release":
      return true;
    case "unsigned":
    case "signed":
    case "notarized":
      return false;
  }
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

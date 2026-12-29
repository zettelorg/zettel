import { expect, it } from "vitest";

import {
  askedOn,
  CERTIFICATE,
  emptyOnes,
  isRefused,
  isRelease,
  levelOf,
  NOTARY,
  noticeFor,
  refusal,
  SECRETS,
  Signer,
  SIGNER,
  signingFrom,
  type Wanted,
  withoutSecrets,
} from "./signing.ts";

const certificate = { CSC_LINK: "TUlJ", CSC_KEY_PASSWORD: "invented" };
const notary = {
  APPLE_API_KEY: "/tmp/key.p8",
  APPLE_API_KEY_ID: "ABCDE12345",
  APPLE_API_ISSUER: "0b0e6f0a",
};
/** What a job gets from an environment that has no secret, or that is not there yet: every name, empty. */
const nothing = {
  CSC_LINK: "",
  CSC_KEY_PASSWORD: "",
  APPLE_API_KEY: "",
  APPLE_API_KEY_ID: "",
  APPLE_API_ISSUER: "",
};

/** Who signs, invented, and the four things that a build can be for. */
const ANA = Signer.named("Ana Example (ABCDE12345)");
const nobody = { signer: null, release: false } as const;
const somebody = { signer: ANA, release: false } as const;
const released = { signer: ANA, release: true } as const;
const every: readonly Wanted[] = [nobody, { signer: null, release: true }, somebody, released];

it("signs with what the environment holds, as the one who is named", () => {
  for (const wanted of [somebody, released]) {
    expect(signingFrom(certificate, wanted)).toEqual({ kind: "signed", as: ANA });
    expect(signingFrom({ ...certificate, ...notary }, wanted)).toEqual({
      kind: "notarized",
      as: ANA,
    });
  }
  expect(signingFrom({}, nobody)).toEqual({ kind: "unsigned" });
});

it("builds unsigned where no secret is set and nobody signs, as before there is a certificate", () => {
  for (const release of [false, true]) {
    expect(signingFrom(nothing, { signer: null, release })).toEqual({ kind: "unsigned" });
    expect(signingFrom({}, { signer: null, release })).toEqual({ kind: "unsigned" });
  }
  expect(signingFrom({ ...nothing, PATH: "/usr/bin" }, nobody)).toEqual({ kind: "unsigned" });
});

it("builds no release unsigned once somebody signs, and anything else that has no secret", () => {
  for (const env of [nothing, {}, { PATH: "/usr/bin" }]) {
    const asked = signingFrom(env, released);
    expect(asked).toEqual({ kind: "unsigned release", as: ANA });
    expect(isRefused(asked)).toBe(true);
    // A pull request, and a build on somebody's own Mac, have no secret and are no release.
    expect(signingFrom(env, somebody)).toEqual({ kind: "unsigned" });
  }
  const words = refusal({ kind: "unsigned release", as: ANA });
  expect(words).toContain(
    "the app is signed as Ana Example (ABCDE12345), and none of Apple's secrets is set",
  );
  expect(words).toContain("SIGNER in desktop/scripts/signing.ts");
});

it("signs as nobody who is not named", () => {
  for (const release of [false, true]) {
    for (const env of [certificate, { ...certificate, ...notary }]) {
      const asked = signingFrom(env, { signer: null, release });
      expect(asked).toEqual({ kind: "unnamed" });
      expect(isRefused(asked)).toBe(true);
    }
  }
  expect(refusal({ kind: "unnamed" })).toContain("nobody is named who signs");
});

it("names nobody yet, or a certificate as the keychain shows it", () => {
  expect(SIGNER ?? ANA).toBeInstanceOf(Signer);
  expect(Signer.read("Ana Example (ABCDE12345)")?.name).toBe("Ana Example (ABCDE12345)");
  for (const wrong of [
    "Developer ID Application: Ana Example (ABCDE12345)",
    "Ana Example",
    "Ana Example (abcde12345)",
    "Ana Example (ABCDE1234)",
    "Ana Example (ABCDE12345) ",
    "(ABCDE12345)",
    "-",
    "",
  ]) {
    expect(Signer.read(wrong), wrong).toBeNull();
    expect(() => Signer.named(wrong), wrong).toThrow(
      "is not the name of a Developer ID certificate",
    );
  }
});

it("takes a version of three numbers for the one of a release", () => {
  for (const version of ["1.2.3", "0.1.0", "10.20.30"]) expect(isRelease(version)).toBe(true);
  for (const version of ["0.0.0-dev", "1.2.3-rc.1", "1.2", "v1.2.3", "1.2.3 ", ""]) {
    expect(isRelease(version), version).toBe(false);
  }
});

it("asks that of a build by the system it is on, its version, and who is named", () => {
  const whole = { ...certificate, ...notary };
  expect(askedOn("darwin", {}, "1.2.3", ANA)).toEqual({ kind: "unsigned release", as: ANA });
  expect(askedOn("darwin", {}, "0.0.0-dev", ANA)).toEqual({ kind: "unsigned" });
  expect(askedOn("darwin", {}, "1.2.3", null)).toEqual({ kind: "unsigned" });
  expect(askedOn("darwin", whole, "1.2.3", ANA)).toEqual({ kind: "notarized", as: ANA });
  expect(askedOn("darwin", whole, "0.0.0-dev", null)).toEqual({ kind: "unnamed" });
  // Linux and Windows sign nothing, whatever is set and whoever is named.
  for (const platform of ["linux", "win32"]) {
    expect(askedOn(platform, whole, "1.2.3", ANA)).toEqual({ kind: "unsigned" });
    expect(askedOn(platform, {}, "1.2.3", ANA)).toEqual({ kind: "unsigned" });
  }
  // Without a name given it is the one that main has.
  const wanted = { signer: SIGNER, release: true };
  expect(askedOn("darwin", certificate, "1.2.3")).toEqual(signingFrom(certificate, wanted));
});

it("takes the certificate alone for a wish to sign, said loudly as not notarized", () => {
  expect(signingFrom({ ...nothing, ...certificate }, somebody)).toEqual({
    kind: "signed",
    as: ANA,
  });
  expect(levelOf("signed")).toBe("warning");
  expect(noticeFor("signed")).toContain("NOT NOTARIZED");
  expect(levelOf("notarized")).toBe("notice");
  expect(levelOf("unsigned")).toBe("notice");
});

it("builds nothing with some of the secrets, and names the ones that are not there", () => {
  // Every mix of the five but the three that mean something.
  const names = [...CERTIFICATE, ...NOTARY];
  const whole = { ...certificate, ...notary };
  const built = new Set(["", "CSC_LINK,CSC_KEY_PASSWORD", names.join(",")]);
  let mixes = 0;
  for (let bits = 0; bits < 2 ** names.length; bits += 1) {
    const set = names.filter((_, at) => (bits & (2 ** at)) !== 0);
    if (built.has(set.join(","))) continue;
    mixes += 1;
    const env = { ...nothing, ...Object.fromEntries(set.map((name) => [name, whole[name]])) };
    for (const wanted of every) expect(signingFrom(env, wanted).kind).toBe("incomplete");
    const asked = signingFrom(env, released);
    if (asked.kind !== "incomplete") continue;
    expect(isRefused(asked)).toBe(true);
    // With one of the notary's set, all five were meant. With the certificate half there, it was meant.
    const meant = set.some((name) => name.startsWith("APPLE_")) ? names : CERTIFICATE;
    const missing = meant.filter((name) => !set.includes(name)).map((name) => SECRETS[name]);
    expect(asked.missing, set.join(",")).toEqual(missing);
    expect(missing.length, set.join(",")).toBeGreaterThan(0);
  }
  expect(mixes).toBe(29);
});

it("says which secrets of the workflow are missing, by the names they have there", () => {
  expect(signingFrom({ ...nothing, CSC_LINK: "TUlJ" }, nobody)).toEqual({
    kind: "incomplete",
    missing: ["MACOS_CERTIFICATE_PASSWORD"],
  });
  expect(signingFrom({ ...certificate, ...notary, APPLE_API_ISSUER: "" }, somebody)).toEqual({
    kind: "incomplete",
    missing: ["APP_STORE_CONNECT_ISSUER_ID"],
  });
  // The keys of the notary sign nothing without the certificate.
  expect(signingFrom(notary, released)).toEqual({
    kind: "incomplete",
    missing: ["MACOS_CERTIFICATE", "MACOS_CERTIFICATE_PASSWORD"],
  });
  const missing = ["MACOS_CERTIFICATE", "MACOS_CERTIFICATE_PASSWORD"] as const;
  expect(refusal({ kind: "incomplete", missing })).toContain(
    "not MACOS_CERTIFICATE, MACOS_CERTIFICATE_PASSWORD.",
  );
});

it("says which of the three a build is", () => {
  expect(noticeFor("notarized")).toBe("The app for macOS is signed and notarized.");
  expect(noticeFor("signed")).toContain("NOT NOTARIZED");
  expect(noticeFor("unsigned")).toContain("not signed");
});

it("keeps what signs from whatever is started after the packaging", () => {
  const env = { ...certificate, ...notary, PATH: "/usr/bin", HOME: "/home/ana" };
  expect(withoutSecrets(env)).toEqual({ PATH: "/usr/bin", HOME: "/home/ana" });
  expect(signingFrom(withoutSecrets(env), somebody)).toEqual({ kind: "unsigned" });
});

it("reads the names that electron-builder reads", () => {
  expect([...CERTIFICATE, ...NOTARY]).toEqual([
    "CSC_LINK",
    "CSC_KEY_PASSWORD",
    "APPLE_API_KEY",
    "APPLE_API_KEY_ID",
    "APPLE_API_ISSUER",
  ]);
  expect(Object.keys(SECRETS)).toEqual([...CERTIFICATE, ...NOTARY]);
});

const names = Object.keys(SECRETS);
const allEmpty = Object.fromEntries(names.map((name) => [name, ""]));

it("names every secret that is there and empty, which the builder would read as set", () => {
  expect(emptyOnes(allEmpty).sort()).toEqual([...names].sort());
});

it("names no secret that is set, and none that is not there", () => {
  expect(emptyOnes({ ...certificate, ...notary })).toEqual([]);
  expect(emptyOnes({})).toEqual([]);
  expect(emptyOnes({ ...certificate, APPLE_API_KEY: "" })).toEqual(["APPLE_API_KEY"]);
});

it("leaves the builder what was decided about: without the empty ones, unsigned is nothing at all", () => {
  expect(signingFrom(allEmpty, { signer: null, release: true })).toEqual({ kind: "unsigned" });
  const seen = Object.fromEntries(
    Object.entries(allEmpty).filter(
      ([name]) => !emptyOnes(allEmpty).some((empty) => empty === name),
    ),
  );
  expect(seen).toEqual({});
});

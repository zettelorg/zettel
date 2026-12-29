import { expect, it } from "vitest";

import {
  CERTIFICATE,
  incomplete,
  levelOf,
  NOTARY,
  noticeFor,
  SECRETS,
  signingFrom,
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

it("signs with what the environment holds, and with nothing else", () => {
  expect(signingFrom({})).toEqual({ kind: "unsigned" });
  expect(signingFrom(certificate)).toEqual({ kind: "signed" });
  expect(signingFrom({ ...certificate, ...notary })).toEqual({ kind: "notarized" });
});

it("builds unsigned where no secret is set, as in an environment that does not exist yet", () => {
  expect(signingFrom(nothing)).toEqual({ kind: "unsigned" });
  expect(signingFrom({ ...nothing, PATH: "/usr/bin" })).toEqual({ kind: "unsigned" });
});

it("takes the certificate alone for a wish to sign, said loudly as not notarized", () => {
  expect(signingFrom({ ...nothing, ...certificate })).toEqual({ kind: "signed" });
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
    const asked = signingFrom(env);
    expect(asked.kind, set.join(",")).toBe("incomplete");
    if (asked.kind !== "incomplete") continue;
    // With one of the notary's set, all five were meant. With the certificate half there, it was meant.
    const meant = set.some((name) => name.startsWith("APPLE_")) ? names : CERTIFICATE;
    const missing = meant.filter((name) => !set.includes(name)).map((name) => SECRETS[name]);
    expect(asked.missing, set.join(",")).toEqual(missing);
    expect(missing.length, set.join(",")).toBeGreaterThan(0);
  }
  expect(mixes).toBe(29);
});

it("says which secrets of the workflow are missing, by the names they have there", () => {
  expect(signingFrom({ ...nothing, CSC_LINK: "TUlJ" })).toEqual({
    kind: "incomplete",
    missing: ["MACOS_CERTIFICATE_PASSWORD"],
  });
  expect(signingFrom({ ...certificate, ...notary, APPLE_API_ISSUER: "" })).toEqual({
    kind: "incomplete",
    missing: ["APP_STORE_CONNECT_ISSUER_ID"],
  });
  // The keys of the notary sign nothing without the certificate.
  expect(signingFrom(notary)).toEqual({
    kind: "incomplete",
    missing: ["MACOS_CERTIFICATE", "MACOS_CERTIFICATE_PASSWORD"],
  });
  expect(incomplete(["MACOS_CERTIFICATE", "MACOS_CERTIFICATE_PASSWORD"])).toContain(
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
  expect(signingFrom(withoutSecrets(env))).toEqual({ kind: "unsigned" });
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

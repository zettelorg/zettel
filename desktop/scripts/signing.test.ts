import { expect, it } from "vitest";

import { CERTIFICATE, NOTARY, noticeFor, signingFrom, withoutSecrets } from "./signing.ts";

const certificate = { CSC_LINK: "TUlJ", CSC_KEY_PASSWORD: "invented" };
const notary = {
  APPLE_API_KEY: "/tmp/key.p8",
  APPLE_API_KEY_ID: "ABCDE12345",
  APPLE_API_ISSUER: "0b0e6f0a",
};

it("signs with what the environment holds, and with nothing else", () => {
  expect(signingFrom({})).toBe("unsigned");
  expect(signingFrom(certificate)).toBe("signed");
  expect(signingFrom({ ...certificate, ...notary })).toBe("notarized");
});

it("takes a secret that is not set, which is empty in a workflow, for none", () => {
  expect(signingFrom({ CSC_LINK: "", CSC_KEY_PASSWORD: "" })).toBe("unsigned");
  expect(signingFrom({ ...certificate, CSC_KEY_PASSWORD: "" })).toBe("unsigned");
  expect(signingFrom({ ...certificate, ...notary, APPLE_API_ISSUER: "" })).toBe("signed");
  // The keys of the notary sign nothing without the certificate.
  expect(signingFrom(notary)).toBe("unsigned");
});

it("says what a build without a secret is, and nothing of one that has them all", () => {
  expect(noticeFor("notarized")).toBeNull();
  expect(noticeFor("signed")).toContain("not notarized");
  expect(noticeFor("unsigned")).toContain("not signed");
});

it("keeps what signs from whatever is started after the packaging", () => {
  const env = { ...certificate, ...notary, PATH: "/usr/bin", HOME: "/home/ana" };
  expect(withoutSecrets(env)).toEqual({ PATH: "/usr/bin", HOME: "/home/ana" });
  expect(signingFrom(withoutSecrets(env))).toBe("unsigned");
});

it("reads the names that electron-builder reads", () => {
  expect([...CERTIFICATE, ...NOTARY]).toEqual([
    "CSC_LINK",
    "CSC_KEY_PASSWORD",
    "APPLE_API_KEY",
    "APPLE_API_KEY_ID",
    "APPLE_API_ISSUER",
  ]);
});

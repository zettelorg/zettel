import { expect, it } from "vitest";

import { failedAt, problemOf, sendsOn, STOPPED, stoppedWorking } from "./problems.ts";

const ORIGIN = "https://notes.example.org";

it.each([
  [-200, "ERR_CERT_COMMON_NAME_INVALID"],
  [-201, "ERR_CERT_DATE_INVALID"],
  [-202, "ERR_CERT_AUTHORITY_INVALID"],
  [-299, "ERR_CERT_END"],
])(
  "says of %d that the certificate is not trusted, and that the app does not go on",
  (code, said) => {
    const words = problemOf(code, said, ORIGIN);
    expect(words).toContain(
      `The certificate of ${ORIGIN} is not one that this computer trusts (${said}).`,
    );
    expect(words).toContain("does not go on");
  },
);

it.each([
  [-102, "ERR_CONNECTION_REFUSED"],
  [-105, "ERR_NAME_NOT_RESOLVED"],
  [-199, "ERR_UNKNOWN"],
  [-300, "ERR_INVALID_URL"],
])("says of %d only that the page could not be loaded", (code, said) => {
  expect(problemOf(code, said, ORIGIN)).toBe(`${ORIGIN} could not be loaded (${said}).`);
});

it("knows the number of a load that was stopped, and the words for a page that crashed", () => {
  expect(STOPPED).toBe(-3);
  expect(stoppedWorking(ORIGIN)).toBe(`The page of ${ORIGIN} stopped working.`);
});

it("names the place whose page did not load, which during a sign-in is not the server", () => {
  expect(failedAt("https://login.example.com/authorize?x=1", ORIGIN)).toBe(
    "https://login.example.com",
  );
  expect(failedAt(`${ORIGIN}/w/family`, ORIGIN)).toBe(ORIGIN);
  // An address that is none, or one without a place of its own, is taken for the server's.
  expect(failedAt("", ORIGIN)).toBe(ORIGIN);
  expect(failedAt("about:blank", ORIGIN)).toBe(ORIGIN);
});

it("says of a server that sends its first page elsewhere what the app does not do", () => {
  const words = sendsOn(ORIGIN);
  expect(words).toContain(`${ORIGIN} sends the app on to another place`);
  expect(words).toContain("at the server's own address");
});

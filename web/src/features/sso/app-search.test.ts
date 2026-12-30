import { describe, expect, it } from "vitest";

import { AppAddress } from "./app-address";
import { readAppSearch } from "./app-search";

const hex = (pair: string) => pair.repeat(32);
const added = `challenge=${hex("ab")}&state=${hex("cd")}&port=49152`;

describe("the address that the desktop app opens in the browser", () => {
  it.each(["sign_in", "again", "link"] as const)("starts %s for the app", (purpose) => {
    expect(readAppSearch(`?provider=oidc&purpose=${purpose}&${added}`)).toEqual({
      provider: "oidc",
      start: {
        purpose: "app",
        app: { purpose, challenge: hex("ab"), state: hex("cd"), port: 49152 },
      },
    });
  });

  it.each([
    "",
    "?purpose=sign_in",
    "?provider=oidc",
    "?provider=oidc&purpose=invite",
    // With only a part of what an app adds, this browser must not be signed in in its place.
    `?provider=oidc&purpose=sign_in&challenge=${hex("ab")}&state=${hex("cd")}`,
    `?provider=oidc&purpose=sign_in&state=${hex("cd")}&port=49152`,
    `?provider=oidc&purpose=sign_in&challenge=x&state=${hex("cd")}&port=49152`,
    `?provider=oidc&purpose=sign_in&challenge=${hex("ab")}&state=${hex("CD")}&port=49152`,
    `?provider=oidc&purpose=sign_in&challenge=${hex("ab")}&state=${hex("cd")}&port=x`,
  ])("is nothing to start at %s", (search) => {
    expect(readAppSearch(search)).toBeNull();
  });
});

describe("the same address in the window of an app that does not know it", () => {
  it.each([
    ["sign_in&next=%2Fw%2Ffamily", { purpose: "sign_in", return_to: "/w/family" }],
    ["again&next=%2Faccount%2Fsecurity", { purpose: "again", return_to: "/account/security" }],
    ["again&next=https%3A%2F%2Fevil.test", { purpose: "again", return_to: "/" }],
    ["sign_in", { purpose: "sign_in", return_to: "/" }],
    ["link&next=%2Faccount%2Fsecurity", { purpose: "link" }],
  ])("starts the sign-in that there was before: %s", (rest, start) => {
    expect(readAppSearch(`?provider=oidc&purpose=${rest}`)).toEqual({ provider: "oidc", start });
  });
});

describe("the address of the app", () => {
  it("is on this computer, by its number", () => {
    const address = `http://127.0.0.1:49152/?state=${hex("cd")}&code=${hex("ab")}`;
    expect(AppAddress.read(address)?.href).toBe(address);
  });

  it.each([
    "",
    "/",
    "http://localhost:49152/?code=x",
    "https://127.0.0.1:49152/?code=x",
    "http://127.0.0.1/?code=x",
    "http://127.0.0.1:49152@evil.test/?code=x",
    "http://127.0.0.1:49152.evil.test/?code=x",
    "http://127.0.0.10:49152/?code=x",
    "javascript:alert(1)//http://127.0.0.1:49152/?",
  ])("is not %s", (address) => {
    expect(AppAddress.read(address)).toBeNull();
  });
});

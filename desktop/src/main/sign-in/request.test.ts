import { describe, expect, it } from "vitest";

import { ServerAddress } from "../server.ts";

import { NOBODY_KNOWS, refusedFor, SignInRequest, TOOK_TOO_LONG } from "./request.ts";

const ORIGIN = "https://notes.example.org";

function server(): ServerAddress {
  const read = ServerAddress.remembered(ORIGIN);
  if (read === null) throw new Error("no address");
  return read;
}

const at = (query: string): string => `${ORIGIN}/app-sign-in?${query}`;
const read = (query: string): SignInRequest | null => SignInRequest.read(at(query), server());

function asked(query: string): SignInRequest {
  const request = read(query);
  if (request === null) throw new Error(`${query} asks for nothing`);
  return request;
}

const OFFER = { challenge: "ab".repeat(32), state: "cd".repeat(32), port: 49_152 };

describe("what a page asks for", () => {
  it("is given to the browser as an address of the same server, without where the window goes", () => {
    const link = asked("provider=oidc&purpose=again&next=%2Fw%2Ffamily").inBrowser(OFFER);
    expect(link?.href).toBe(
      at(
        `provider=oidc&purpose=again&challenge=${OFFER.challenge}&state=${OFFER.state}&port=49152`,
      ),
    );
  });

  it.each([
    ["no provider", "purpose=sign_in"],
    ["a provider that is no name", "provider=..%2Fx&purpose=sign_in"],
    ["no purpose", "provider=oidc"],
    ["a purpose for the window", "provider=oidc&purpose=invite"],
    ["another place to go to", "provider=oidc&purpose=sign_in&next=https%3A%2F%2Fexample.com"],
    [
      "another place that looks like a path",
      "provider=oidc&purpose=sign_in&next=%2F%2Fexample.com",
    ],
  ])("is nothing with %s", (_what, query) => {
    expect(read(query)).toBeNull();
  });

  it("is nothing at another address", () => {
    const query = "provider=oidc&purpose=sign_in";
    for (const other of [
      `https://example.com/app-sign-in?${query}`,
      `${ORIGIN}/app-sign-in/question?${query}`,
      `${ORIGIN}/app-sign-in/stop`,
      `${ORIGIN}/login?${query}`,
      "",
    ]) {
      expect(SignInRequest.read(other, server()), other).toBeNull();
    }
  });

  it("is the same one when all of it is the same", () => {
    const one = asked("provider=oidc&purpose=sign_in&next=%2Fw%2Fa");
    expect(one.is(asked("purpose=sign_in&next=%2Fw%2Fa&provider=oidc"))).toBe(true);
    for (const other of [
      "provider=oidc&purpose=again&next=%2Fw%2Fa",
      "provider=other&purpose=sign_in&next=%2Fw%2Fa",
      "provider=oidc&purpose=sign_in&next=%2Fw%2Fb",
    ]) {
      expect(one.is(asked(other)), other).toBe(false);
    }
  });
});

describe("where the window goes when it is over", () => {
  const signIn = asked("provider=oidc&purpose=sign_in&next=%2Fw%2Fa%3Fx%3D1%23top");
  const link = asked("provider=oidc&purpose=link&next=%2Faccount%2Fsecurity");

  it("is where the page said, without a place in it, so that the page is loaded anew", () => {
    expect(signIn.after({ kind: "signed_in" })?.path).toBe("/w/a?x=1");
    expect(asked("provider=oidc&purpose=again").after({ kind: "signed_in" })?.path).toBe("/");
  });

  it("is the question about a connection", () => {
    expect(link.after({ kind: "asked" })?.path).toBe("/connect");
  });

  it("is the page that says why nobody was signed in", () => {
    expect(signIn.after(TOOK_TOO_LONG)?.path).toBe("/login?sso=expired&next=%2Fw%2Fa%3Fx%3D1");
    expect(link.after(refusedFor("already_linked"))?.path).toBe(
      "/account/security?sso=already_linked",
    );
  });

  it("has no word in it that is not one", () => {
    expect(refusedFor("no_account")).toEqual({ kind: "refused", why: "no_account" });
    for (const why of ["", "a b", "x&next=//example.com", "<b>", "A", "x".repeat(41), "a\n"]) {
      expect(refusedFor(why), why).toEqual(NOBODY_KNOWS);
    }
  });
});

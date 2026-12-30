/**
 * The app acts on two answers of the server that it only sees go by: the one that begins a sign-in at a
 * provider, and the one that ends a session. It knows them by their address, method and status, which are
 * written down a second time here. The first time is the document of the server, so this compares the two.
 */
import { describe, expect, it } from "vitest";

import { beginsSignIn, endsSession, SIGN_OUT } from "../src/main/navigation.ts";
import { ServerAddress } from "../src/main/server.ts";
import { CLAIM, endOf } from "../src/main/sign-in/claim.ts";
import { PURPOSES, SignInRequest, START, STOP } from "../src/main/sign-in/request.ts";

import { fromRepo } from "./repo.ts";

const DOCUMENT: unknown = JSON.parse(fromRepo("api/openapi.json"));

function at(value: unknown, ...keys: string[]): unknown {
  let found = value;
  for (const key of keys) {
    if (typeof found !== "object" || found === null) return undefined;
    found = Reflect.get(found, key);
  }
  return found;
}

/** The statuses with which a route says that it did what it was asked. */
function successes(path: string, method: string): number[] {
  const responses = at(DOCUMENT, "paths", path, method, "responses");
  if (typeof responses !== "object" || responses === null) {
    throw new Error(`the server has no ${method} ${path}`);
  }
  return Object.keys(responses)
    .map(Number)
    .filter((status) => status >= 200 && status < 300);
}

function server(): ServerAddress {
  const address = ServerAddress.remembered("https://notes.example.org");
  if (address === null) throw new Error("no address of a server");
  return address;
}

const ORIGIN = "https://notes.example.org";

describe("what the app knows of the server's routes", () => {
  it("is how the server ends a session", () => {
    const [status, ...more] = successes(SIGN_OUT, "post");
    expect(more).toEqual([]);
    const request = { method: "POST", statusCode: status ?? 0, url: `${ORIGIN}${SIGN_OUT}` };
    expect(endsSession(request, server())).toBe(true);
  });

  it("is how the server begins a sign-in at a provider", () => {
    const path = "/api/auth/sso/{provider}/start";
    const [status, ...more] = successes(path, "post");
    expect(more).toEqual([]);
    const url = `${ORIGIN}${path.replace("{provider}", "main")}`;
    expect(beginsSignIn({ method: "POST", statusCode: status ?? 0, url }, server())).toBe(true);
  });
});

/** What a schema of the server has, by its name. */
const schema = (name: string, ...keys: string[]): unknown =>
  at(DOCUMENT, "components", "schemas", name, ...keys);

describe("what the app knows of a sign-in in the browser of the system", () => {
  it("is where the server takes a code, and what it takes with it", () => {
    expect(successes(CLAIM, "post")).toEqual([200]);
    const claim = schema("ClaimAppSession", "properties");
    expect(Object.keys(claim ?? {}).sort()).toEqual(["code", "purpose", "verifier"]);
    expect(schema("AppSignInPurpose", "enum")).toEqual([...PURPOSES]);
  });

  it("is each way in which the server says that it ended", () => {
    const ends = schema("AppSignInEnd", "oneOf");
    const words = (Array.isArray(ends) ? ends : []).map((end) =>
      at(end, "properties", "end", "enum", "0"),
    );
    expect(words).toEqual(["signed_in", "asked", "refused"]);
    const kinds = words.map((end) => {
      const body = JSON.stringify({ end, why: "expired" });
      return endOf({ kind: "answered", status: 200, body }).kind;
    });
    expect(kinds).toEqual(words);
  });

  it("is where the web app goes for it", () => {
    const leaving = fromRepo("web/src/features/sso/leave.ts");
    expect(leaving).toContain(`const START = "${START}";`);
    expect(leaving).toContain(`const STOP = "${STOP}";`);
    expect(leaving).toContain("new URLSearchParams({ provider, purpose, next })");
  });

  it("is what the page of the web app reads in the browser", () => {
    const target = `${ORIGIN}${START}?provider=oidc&purpose=again&next=%2Fw%2Fa`;
    const offer = { challenge: "ab".repeat(32), state: "cd".repeat(32), port: 49_152 };
    const link = SignInRequest.read(target, server())?.inBrowser(offer);
    const given = [...new URL(link?.href ?? "").searchParams.keys()];
    expect(given).toEqual(["provider", "purpose", "challenge", "state", "port"]);
    const reading = fromRepo("web/src/features/sso/app-search.ts");
    expect(reading).toContain(`const added = ["challenge", "state", "port"] as const;`);
    for (const name of ["provider", "purpose", "next"]) {
      expect(reading).toContain(`search.get("${name}")`);
    }
  });
});

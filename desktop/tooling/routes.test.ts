/**
 * The app acts on two answers of the server that it only sees go by: the one that begins a sign-in at a
 * provider, and the one that ends a session. It knows them by their address, method and status, which are
 * written down a second time here. The first time is the document of the server, so this compares the two.
 */
import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { beginsSignIn, endsSession, SIGN_OUT } from "../src/main/navigation.ts";
import { ServerAddress } from "../src/main/server.ts";

const DOCUMENT: unknown = JSON.parse(
  readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8"),
);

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

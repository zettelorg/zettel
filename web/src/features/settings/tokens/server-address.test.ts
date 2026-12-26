import { describe, expect, it } from "vitest";

import { forZtl, reachOf } from "./server-address";

describe("reachOf", () => {
  it.each([
    "https://notes.example.org",
    "https://zettel.smith.family",
    "https://8.8.8.8",
    "https://172.32.0.1",
    "https://100.128.0.1",
  ])("takes %s for an address that the internet can reach", (origin) => {
    expect(reachOf(origin)).toEqual({ from: "internet" });
  });

  it.each([
    ["http://notes.example.org", "no_https"],
    ["http://localhost:8080", "no_https"],
    ["https://localhost", "private_name"],
    ["https://nas", "private_name"],
    ["https://zettel.local", "private_name"],
    ["https://notes.home.arpa", "private_name"],
    ["https://box.internal", "private_name"],
    ["https://app.localhost", "private_name"],
    ["https://192.168.1.20", "private_name"],
    ["https://10.0.0.5", "private_name"],
    ["https://172.16.4.1", "private_name"],
    ["https://172.31.255.255", "private_name"],
    ["https://127.0.0.1", "private_name"],
    ["https://169.254.10.1", "private_name"],
    ["https://100.100.20.3", "private_name"],
    ["https://[::1]", "private_name"],
    ["https://[fd12:3456::1]", "private_name"],
    ["https://notes.example.org:8443", "other_port"],
    ["not an address", "private_name"],
  ] as const)("knows that %s is not one (%s)", (origin, why) => {
    expect(reachOf(origin)).toEqual({ from: "here", why });
  });

  it("does not mind capitals, or the port that is the usual one", () => {
    expect(reachOf("https://Notes.Example.org:443")).toEqual({ from: "internet" });
    expect(reachOf("https://ZETTEL.LOCAL")).toEqual({ from: "here", why: "private_name" });
  });
});

// The same rule as `ztl` has: crates/cli/src/profile.rs, `refuse_plain_http`.
describe("forZtl", () => {
  it.each([
    "https://notes.example.org",
    "https://192.168.1.20:8443",
    "http://localhost:8080",
    "http://127.0.0.1:8080",
    "http://127.8.9.10",
    "http://[::1]:8080",
  ])("knows that ztl signs in to %s as it is", (origin) => {
    expect(forZtl(origin)).toBe("accepted");
  });

  it.each([
    "http://192.168.1.20:8080",
    "http://nas:8080",
    "http://notes.example.org",
    "http://app.localhost",
    "http://[fd12:3456::1]",
    "not an address",
  ])("knows that ztl has to be told to accept %s", (origin) => {
    expect(forZtl(origin)).toBe("needs_consent");
  });
});

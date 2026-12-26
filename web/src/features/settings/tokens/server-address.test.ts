import { describe, expect, it } from "vitest";

import { reachOf } from "./server-address";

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

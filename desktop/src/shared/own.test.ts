import { describe, expect, it } from "vitest";

import { holds, isOwnPage, type Told } from "./own.ts";

const SERVER = "https://notes.example.org";
const page: Told = { top: true, origin: SERVER, address: `${SERVER}/w/family` };

describe("the server's own page", () => {
  it("is the page of the window, with the origin and an address of the server", () => {
    expect(isOwnPage(page, SERVER)).toBe(true);
  });

  it.each<[string, Told]>([
    ["a frame in it", { ...page, top: false }],
    // What the server serves with `Content-Security-Policy: sandbox`: at its address, in no origin.
    ["a document in an origin of its own", { ...page, origin: "null" }],
    ["a document of another origin", { ...page, origin: "https://example.com" }],
    ["the same name over http", { ...page, origin: "http://notes.example.org" }],
    ["another port", { ...page, origin: "https://notes.example.org:8443" }],
    ["a page that the page put together", { ...page, address: `blob:${SERVER}/1` }],
    ["an empty page with the origin of the server", { ...page, address: "about:blank" }],
    ["a page of another place", { ...page, address: "https://example.com/" }],
    ["nothing that is an address", { ...page, address: "" }],
  ])("is not %s", (_what, told) => {
    expect(isOwnPage(told, SERVER)).toBe(false);
  });
});

describe("an address of a server", () => {
  it.each([
    `${SERVER}/`,
    `${SERVER}/w/family?x=1#top`,
    "https://NOTES.example.org/",
    "https://notes.example.org:443/",
  ])("is %s", (address) => {
    expect(holds(SERVER, address)).toBe(true);
  });

  it.each([
    "http://notes.example.org/",
    "https://notes.example.org:8443/",
    "https://notes.example.org.example.com/",
    "https://example.com/https://notes.example.org/",
    `blob:${SERVER}/1`,
    `filesystem:${SERVER}/temporary/x`,
    "about:blank",
    "data:text/html,x",
    "",
  ])("is not %s", (address) => {
    expect(holds(SERVER, address)).toBe(false);
  });
});

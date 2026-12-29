import { describe, expect, it } from "vitest";

import { LIMITS, MEMBERS, readLink, readNotice, readUnread, ServerPath } from "./bridge.ts";

const ORIGIN = "https://notes.example.org";
const NOTICE = {
  title: "Ana wrote to you",
  body: "On the page Garden",
  tag: "mention-1",
  path: "/w/family",
};

describe("a path of the server", () => {
  it.each([
    ["/", `${ORIGIN}/`],
    ["/w/family/p/abc", `${ORIGIN}/w/family/p/abc`],
    ["/w/family?tab=notes#top", `${ORIGIN}/w/family?tab=notes#top`],
    ["/w/../x", `${ORIGIN}/x`],
  ])("reads %s", (raw, href) => {
    const path = ServerPath.read(raw, ORIGIN);
    expect(path?.href).toBe(href);
    // What the main process is sent is read there once more, and is the same place.
    expect(ServerPath.read(path?.path, ORIGIN)?.href).toBe(href);
  });

  it.each([
    "https://example.org/",
    "//example.org/w/family",
    "/\\example.org",
    "\\\\example.org",
    "/\t/example.org",
    "w/family",
    "",
    " /w/family",
    "javascript:alert(1)",
    "file:///etc/passwd",
    `/${"x".repeat(LIMITS.address)}`,
    // A path of this server whose own text, once it is sent on and read again, names another one.
    "/.//example.org",
    "/x/..//example.org/w",
  ])("refuses %j, which is no path or names another place", (raw) => {
    expect(ServerPath.read(raw, ORIGIN)).toBeNull();
  });

  it("measures a path as it is sent on, which is longer than it was typed", () => {
    // One such letter is nine once it is encoded.
    const typed = `/${"字".repeat(300)}`;
    expect(typed.length).toBeLessThan(LIMITS.address);
    expect(ServerPath.read(typed, ORIGIN)).toBeNull();
    const short = ServerPath.read(`/${"字".repeat(200)}`, ORIGIN);
    expect(ServerPath.read(short?.path, ORIGIN)?.href).toBe(short?.href);
  });

  it.each([7, null, undefined, {}, ["/w"]])("refuses %j, which is no text", (raw) => {
    expect(ServerPath.read(raw, ORIGIN)).toBeNull();
  });
});

describe("a notification", () => {
  it("is read when every part is what it has to be", () => {
    const notice = readNotice(NOTICE, ORIGIN);
    expect(notice).toMatchObject({ title: NOTICE.title, body: NOTICE.body, tag: NOTICE.tag });
    expect(notice?.at.href).toBe(`${ORIGIN}/w/family`);
    expect(readNotice({ ...NOTICE, body: "" }, ORIGIN)).not.toBeNull();
    expect(readNotice({ ...NOTICE, title: "x".repeat(LIMITS.title) }, ORIGIN)).not.toBeNull();
  });

  it.each([
    ["a title that is too long", { ...NOTICE, title: "x".repeat(LIMITS.title + 1) }],
    ["a title of nothing", { ...NOTICE, title: "  " }],
    ["a text that is too long", { ...NOTICE, body: "x".repeat(LIMITS.body + 1) }],
    ["a tag that is too long", { ...NOTICE, tag: "x".repeat(LIMITS.tag + 1) }],
    ["no tag", { ...NOTICE, tag: "" }],
    ["a number for a text", { ...NOTICE, body: 7 }],
    ["an address for a path", { ...NOTICE, path: "https://example.org/" }],
    ["a missing part", { title: NOTICE.title, body: NOTICE.body, tag: NOTICE.tag }],
    ["text", "a notification"],
    ["nothing", null],
  ])("is refused with %s", (_what, raw) => {
    expect(readNotice(raw, ORIGIN)).toBeNull();
  });
});

describe("a count for the icon", () => {
  it.each([0, 1, LIMITS.unread])("takes %d", (count) => {
    expect(readUnread(count)).toBe(count);
  });

  it.each([-1, 1.5, LIMITS.unread + 1, Number.NaN, Infinity, "3", null, [3]])(
    "refuses %j",
    (count) => {
      expect(readUnread(count)).toBeNull();
    },
  );
});

describe("an address for the system's browser", () => {
  it.each(["https://example.org/garden", "http://example.org/", "mailto:ana@example.org"])(
    "takes %s",
    (address) => {
      expect(readLink(address)?.href).toBe(address);
    },
  );

  it.each([
    "file:///etc/passwd",
    "javascript:alert(1)",
    "smb://example.org/share",
    "data:text/html,x",
    "zettel-app://picker/index.html",
    "https://ana:secret@example.org/",
    "https://ana@example.org/",
    "example.org",
    "",
    `https://example.org/${"x".repeat(LIMITS.address)}`,
    7,
    null,
  ])("refuses %j", (address) => {
    expect(readLink(address)).toBeNull();
  });
});

it("names the four members of the bridge, and no other", () => {
  expect([...MEMBERS].sort()).toEqual(["notify", "openExternal", "setUnread", "version"]);
});

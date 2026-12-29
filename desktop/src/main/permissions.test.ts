import { describe, expect, it } from "vitest";

import { allowed, mayDownload } from "./permissions.ts";
import { ServerAddress } from "./server.ts";

function server(origin: string): ServerAddress {
  const read = ServerAddress.remembered(origin);
  if (read === null) throw new Error(`${origin} is no origin`);
  return read;
}

const SERVER = server("https://notes.example.org");
const page = { address: "https://notes.example.org/w/family", topFrame: true };
const frame = { address: "https://notes.example.org/sandbox/still", topFrame: false };
const stranger = { address: "https://example.com/", topFrame: true };

describe("what a page may ask the browser for", () => {
  it("is the whole screen, for anybody", () => {
    for (const asking of [page, frame, stranger, { address: null, topFrame: false }]) {
      expect(allowed("fullscreen", asking, SERVER)).toBe(true);
    }
  });

  it("is writing to the clipboard, for the server's own page alone", () => {
    expect(allowed("clipboard-sanitized-write", page, SERVER)).toBe(true);
    expect(allowed("clipboard-sanitized-write", frame, SERVER)).toBe(false);
    expect(allowed("clipboard-sanitized-write", stranger, SERVER)).toBe(false);
    expect(allowed("clipboard-sanitized-write", { address: null, topFrame: true }, SERVER)).toBe(
      false,
    );
  });

  // The names that Electron has today. One that it adds later is refused like these, by the same line.
  it.each([
    "clipboard-read",
    "notifications",
    "media",
    "mediaKeySystem",
    "geolocation",
    "midi",
    "midiSysex",
    "pointerLock",
    "keyboardLock",
    "openExternal",
    "window-management",
    "display-capture",
    "speaker-selection",
    "storage-access",
    "top-level-storage-access",
    "idle-detection",
    "fileSystem",
    "hid",
    "serial",
    "usb",
    "deprecated-sync-clipboard-read",
    "unknown",
    "something that a browser adds later",
    "",
  ])("is never %j, not even for the server's own page", (permission) => {
    expect(allowed(permission, page, SERVER)).toBe(false);
  });
});

describe("what a page may save to the disk", () => {
  it("is a file of the server, or one that its page made", () => {
    expect(mayDownload("https://notes.example.org/api/workspaces/1/files/2", SERVER)).toBe(true);
    expect(mayDownload("blob:https://notes.example.org/0b0e6f0a", SERVER)).toBe(true);
  });

  it.each([
    "https://example.com/setup.exe",
    "blob:https://example.com/0b0e6f0a",
    "blob:https://notes.example.org.example.com/0b0e6f0a",
    "http://notes.example.org/file",
    "file:///etc/passwd",
    "data:application/octet-stream,x",
    "",
  ])("is not %j", (address) => {
    expect(mayDownload(address, SERVER)).toBe(false);
  });
});

import { describe, expect, it } from "vitest";

import { PICKER_PAGE } from "../shared/picker.ts";

import { Inputs } from "./inputs.ts";
import { pickerPage, serverPage, windowPage, type Sender } from "./sender.ts";
import { ServerAddress } from "./server.ts";
import { NONE, remember } from "./store.ts";
import type { ServerWindow, Shown } from "./windows.ts";

function windowOf(origin: string, kind: ServerWindow["kind"]): ServerWindow {
  const address = ServerAddress.remembered(origin);
  if (address === null) throw new Error(`${origin} is no origin`);
  const [, server] = remember(NONE, address);
  return { kind, server, journey: "home", inputs: new Inputs() };
}

const main = windowOf("https://notes.example.org", "server");
const capture = windowOf("https://notes.example.org", "capture");
const picker: Shown = { kind: "picker" };
/** A document whose origin is the one of its address, as most are. */
const originOf = (address: string): string =>
  URL.canParse(address) ? new URL(address).origin : "null";
const top = (address: string, origin = originOf(address)): Sender["frame"] => ({
  address,
  origin,
  top: true,
});
const inner = (address: string): Sender["frame"] => ({
  address,
  origin: originOf(address),
  top: false,
});
const SEALED = "https://notes.example.org/api/files/1";

describe("the page of a server", () => {
  it("is the top frame of its window, at an address of that server and with its origin", () => {
    expect(serverPage({ window: main, frame: top("https://notes.example.org/w/family") })).toBe(
      main,
    );
    expect(serverPage({ window: capture, frame: top("https://notes.example.org/capture") })).toBe(
      capture,
    );
  });

  it.each<[string, Sender]>([
    [
      "a frame in the page",
      { window: main, frame: inner("https://notes.example.org/sandbox/still") },
    ],
    ["a frame of another place", { window: main, frame: inner("https://example.com/") }],
    [
      "a provider's page in the window",
      { window: main, frame: top("https://login.example.com/authorize") },
    ],
    ["the server over http", { window: main, frame: top("http://notes.example.org/") }],
    [
      "a document that the server keeps in an origin of its own",
      { window: main, frame: top("https://notes.example.org/api/files/1", "null") },
    ],
    [
      "a document of another origin that says the server's address",
      { window: main, frame: top("https://notes.example.org/", "https://example.com") },
    ],
    [
      "a page that the page put together",
      { window: main, frame: top("blob:https://notes.example.org/1", "https://notes.example.org") },
    ],
    ["an empty page", { window: main, frame: top("about:blank") }],
    [
      "an empty page that has the origin of the server",
      { window: main, frame: top("about:blank", "https://notes.example.org") },
    ],
    ["a frame that is gone", { window: main, frame: null }],
    [
      "the screen that chooses a server",
      { window: picker, frame: top("https://notes.example.org/") },
    ],
    ["a window of nobody", { window: null, frame: top("https://notes.example.org/") }],
  ])("is not %s", (_who, sender) => {
    expect(serverPage(sender)).toBeNull();
  });
});

describe("the page of a window, whoever's it is", () => {
  it.each<[string, Sender["frame"]]>([
    ["the server's own page", top("https://notes.example.org/w/family")],
    ["a provider's page, while the window is there", top("https://login.example.com/authorize")],
    ["a document that the server keeps in an origin of its own", top(SEALED, "null")],
    ["an empty page", top("about:blank")],
  ])("is the top frame of a window of a server: %s", (_what, frame) => {
    expect(windowPage({ window: main, frame })).toBe(main);
    expect(windowPage({ window: capture, frame })).toBe(capture);
  });

  it.each<[string, Sender]>([
    ["a frame of the server in the page", { window: main, frame: inner(SEALED) }],
    ["a frame of another place", { window: main, frame: inner("https://example.com/") }],
    ["a frame that is gone", { window: main, frame: null }],
    ["the screen that chooses a server", { window: picker, frame: top(PICKER_PAGE) }],
    ["a window of nobody", { window: null, frame: top("https://notes.example.org/") }],
  ])("is not %s", (_who, sender) => {
    expect(windowPage(sender)).toBeNull();
  });
});

describe("the screen that chooses a server", () => {
  it("is the top frame of its window, at its one address", () => {
    expect(pickerPage({ window: picker, frame: top(PICKER_PAGE) }, PICKER_PAGE)).toBe(true);
  });

  it.each<[string, Sender]>([
    ["a frame in it", { window: picker, frame: inner(PICKER_PAGE) }],
    ["another file of the app", { window: picker, frame: top("zettel-app://picker/picker.js") }],
    ["its address with more", { window: picker, frame: top(`${PICKER_PAGE}?x=1`) }],
    [
      "a page of a server in its window",
      { window: picker, frame: top("https://notes.example.org/") },
    ],
    ["a frame that is gone", { window: picker, frame: null }],
    ["the window of a server at its address", { window: main, frame: top(PICKER_PAGE) }],
    ["a window of nobody", { window: null, frame: top(PICKER_PAGE) }],
  ])("is not %s", (_who, sender) => {
    expect(pickerPage(sender, PICKER_PAGE)).toBe(false);
  });
});

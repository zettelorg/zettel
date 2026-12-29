import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { readNotice, type Notice } from "../shared/bridge.ts";

import { dropNotices, showNotice } from "./notices.ts";
import { ServerAddress } from "./server.ts";
import { NONE, remember, type Remembered } from "./store.ts";

/** What the system was handed for each notification, and how to press it. */
const made = vi.hoisted(
  (): { given: { title: string; body: string }[]; press: (() => void)[] } => ({
    given: [],
    press: [],
  }),
);

vi.mock("electron", () => ({
  app: {},
  Notification: class {
    constructor(options: { title: string; body: string }) {
      made.given.push(options);
    }

    on(event: string, then: () => void): void {
      if (event === "click") made.press.push(then);
    }

    show(): void {
      // Nothing is drawn here.
    }

    close(): void {
      // Nor taken away.
    }
  },
}));

const ORIGIN = "https://notes.example.org";

function server(): Remembered {
  const address = ServerAddress.remembered(ORIGIN);
  if (address === null) throw new Error("no address");
  return remember(NONE, address)[1];
}

function notice(title: string, body: string, tag = "one"): Notice {
  const read = readNotice({ title, body, tag, path: "/w/family" }, ORIGIN);
  if (read === null) throw new Error("no notice");
  return read;
}

/** What a page that means harm writes under the title: a link to a file, and a picture to fetch. */
const HOSTILE =
  '<b>bold</b> <a href="file:///etc/passwd">a link</a> & <img src="smb://host/x.png">';

const real = process.platform;
function on(platform: NodeJS.Platform): void {
  Object.defineProperty(process, "platform", { value: platform });
}

let chosen: Remembered;
beforeEach(() => {
  made.given.length = 0;
  made.press.length = 0;
  chosen = server();
});
afterEach(() => {
  dropNotices(chosen);
  on(real);
});

describe("a notification that a page asked for", () => {
  it("reaches a system that reads markup as text and as nothing else", () => {
    on("linux");
    showNotice(chosen, notice("Ana wrote", HOSTILE), () => undefined);
    expect(made.given).toEqual([
      {
        title: "Ana wrote",
        body: '&lt;b&gt;bold&lt;/b&gt; &lt;a href="file:///etc/passwd"&gt;a link&lt;/a&gt; &amp; &lt;img src="smb://host/x.png"&gt;',
      },
    ]);
    // No sign that begins markup is left in what the system gets.
    expect(made.given[0]?.body).not.toMatch(/[<>]|&(?!amp;|lt;|gt;)/);
  });

  it.each<NodeJS.Platform>(["darwin", "win32"])(
    "reaches a system that takes it as text as it was written: %s",
    (platform) => {
      on(platform);
      showNotice(chosen, notice("Ana wrote", HOSTILE), () => undefined);
      expect(made.given).toEqual([{ title: "Ana wrote", body: HOSTILE }]);
    },
  );

  it("opens the path that it was given when it is pressed", () => {
    on("linux");
    const pressed: string[] = [];
    showNotice(chosen, notice("Ana wrote", "to you"), (at) => pressed.push(at.path));
    made.press[0]?.();
    expect(pressed).toEqual(["/w/family"]);
  });
});

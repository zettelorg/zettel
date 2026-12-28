import { Buffer } from "node:buffer";
import { createServer, type Server } from "node:http";

import { type BrowserContext, expect, type Locator, type Page } from "@playwright/test";

import { ORIGIN } from "./support/app.ts";

/** What the browser tests of link previews and embeds share. */

/** The one address of this machine that the server under test may fetch (`web/e2e/embeds.env`). */
function allowed(): string {
  const value = process.env["ZETTEL_LINK_PREVIEWS_ALLOW"] ?? "";
  if (!/^127\.0\.0\.1:\d+$/.test(value)) {
    throw new Error(
      "ZETTEL_LINK_PREVIEWS_ALLOW is not one address of this machine: see embeds.env",
    );
  }
  return value;
}

/** A picture of four dots, which a browser draws. */
const PICTURE = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAFklEQVQI12Ps33aMgYGBiYGBgYGBAQAYdwIPuSNf8AAAAABJRU5ErkJggg==",
  "base64",
);

export const TITLE = "A trip to the coast";
export const DESCRIPTION = "Three days by the sea, and what to bring.";

const TRIP = `<!doctype html><html><head><title>Trip</title>
<meta property="og:title" content="${TITLE}">
<meta property="og:description" content="${DESCRIPTION}">
<meta property="og:image" content="/coast.png">
</head><body><script src="/script.js"></script><img src="/tracker.gif"></body></html>`;

/**
 * Somebody else's site, which the server under test fetches for a preview. It writes down what was
 * asked of it and by whom: the server names itself, and a browser would not.
 */
export class Site {
  /** What was asked for: the path, and what the one who asked calls itself. */
  readonly heard: { path: string; by: string }[] = [];
  readonly address = `http://${allowed()}`;
  private readonly server: Server;

  private constructor() {
    this.server = createServer((request, response) => {
      const path = request.url ?? "";
      this.heard.push({ path, by: request.headers["user-agent"] ?? "" });
      if (path === "/trip") response.setHeader("content-type", "text/html").end(TRIP);
      else if (path === "/coast.png") response.setHeader("content-type", "image/png").end(PICTURE);
      else response.writeHead(path === "/broken" ? 500 : 404).end("");
    });
  }

  static async open(): Promise<Site> {
    const site = new Site();
    const [host = "", port = ""] = allowed().split(":");
    await new Promise<void>((resolve) => {
      site.server.listen(Number(port), host, resolve);
    });
    return site;
  }

  /** The paths that were asked for, in their order. */
  get paths(): string[] {
    return this.heard.map(({ path }) => path);
  }

  close(): void {
    this.server.closeAllConnections();
    this.server.close();
  }
}

/** The addresses that a page and its frames ask for, of any server but the one of the app. */
export function elsewhere(page: Page): () => string[] {
  const asked: string[] = [];
  page.on("request", (request) => {
    const url = request.url();
    if (/^https?:/.test(url) && !url.startsWith(`${ORIGIN}/`)) asked.push(url);
  });
  return () => [...asked];
}

/** The sites whose players a page may show. */
const PLAYERS =
  /^https:\/\/(www\.youtube-nocookie\.com|player\.vimeo\.com|www\.openstreetmap\.org|www\.loom\.com|open\.spotify\.com)\//;

/** What stands in for a player: it says where it is, and has one button. */
export const PLAYER = `<!doctype html><title>A player</title><p id="at"></p><button id="play">Play</button>
<script>document.getElementById("at").textContent = location.pathname</script>`;

/**
 * Answers for the sites of the players, so that no test depends on them: the browser asks as it
 * would, under the policy of the app, and gets `body` for every address of theirs.
 */
export async function standIn(context: BrowserContext, body: string = PLAYER): Promise<void> {
  await context.route(PLAYERS, (route) => route.fulfill({ contentType: "text/html", body }));
}

export const VIDEO = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
/** What the table of the server makes of that link. */
export const VIDEO_FRAME = "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ";
export const MAP = "https://www.openstreetmap.org/#map=15/52.3702/4.8952";

/** The blocks that show a link as that. */
export const shows = (page: Page, as: "link_preview" | "embed"): Locator =>
  page.locator(`.ProseMirror > .blk[data-shows="${as}"]`);

/** The card of a preview. The line with the same link is not to be seen while the card is. */
export const card = (block: Locator): Locator => block.locator("a.link-card");

/** Fails unless the picture of the card is a file of this server that the browser has drawn. */
export async function expectOwnPicture(block: Locator, path: RegExp): Promise<void> {
  const picture = card(block).locator("img");
  await expect(picture).toHaveAttribute("src", path);
  await expect(picture).toHaveJSProperty("complete", true);
  await expect(picture).toHaveJSProperty("naturalWidth", 2);
}

/** A moment in which a page would have asked for whatever it asks for by itself. */
export const settle = (page: Page): Promise<unknown> =>
  page.evaluate("new Promise((end) => requestAnimationFrame(() => setTimeout(end, 300)))");

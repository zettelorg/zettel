import { Buffer } from "node:buffer";
import { createServer, type Server } from "node:http";

import { type BrowserContext, expect, type Locator, type Page, type Route } from "@playwright/test";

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

/** The sites whose players a page may show. */
const PLAYERS =
  /^https:\/\/(www\.youtube-nocookie\.com|player\.vimeo\.com|www\.openstreetmap\.org|www\.loom\.com|open\.spotify\.com)\//;

/** What stands in for a player: it says where it is, and has one button. */
export const PLAYER = `<!doctype html><title>A player</title><p id="at"></p><button id="play">Play</button>
<script>document.getElementById("at").textContent = location.pathname</script>`;

/** What the sites of the players answer with, and no other site with anything. */
export const players =
  (body: string = PLAYER): Answers =>
  (url) =>
    PLAYERS.test(url.href) ? body : null;

/** The page that an address of another server answers with, or nothing where no server is. */
export type Answers = (url: URL) => string | null;

/** What a look has seen since the look before it. */
export interface Seen {
  /** The addresses that were asked of other servers, in their order. */
  others: string[];
  /** What was sent to this server to change something: the method and the path. */
  changes: string[];
}

/**
 * The addresses that nothing but a test asks for, its looks: one of this server, one that a page
 * may show in a frame, as it may a player, and one of a site of its own for a tab.
 */
const LOOKS = {
  request: `${ORIGIN}/a-look-of-the-test/`,
  frame: "https://www.youtube-nocookie.com/embed/a-look-of-the-test-",
  tab: "https://a-look-of-the-test.example/",
} as const;

const isLook = (address: string) => Object.values(LOOKS).some((look) => address.startsWith(look));

/**
 * What a look of a test asks for, so that it comes after whatever the page did before it. `request`:
 * what a page asks for where it is. `frame`: also a page that a frame goes to, or the tab. `tab`:
 * also the page of a tab that is opened.
 */
export type Road = keyof typeof LOOKS;

/** What was seen, in its order, with the looks of the test among it. */
class Row {
  private readonly seen: string[] = [];
  private read = 0;

  add(what: string): void {
    this.seen.push(what);
  }

  has(what: string): boolean {
    return this.seen.includes(what);
  }

  get all(): string[] {
    return this.seen.filter((what) => !isLook(what));
  }

  /** What came after the looks before these, and before the last of these. */
  until(looks: readonly string[]): string[] {
    const at = looks.map((look) => this.seen.indexOf(look));
    if (at.includes(-1)) throw new Error("A look of the test did not go the way of the requests");
    const last = Math.max(...at);
    const news = this.seen.slice(this.read, last).filter((what) => !isLook(what));
    this.read = last + 1;
    return news;
  }
}

/**
 * What the pages of a context ask of other servers than the app's, and what they send to the app's.
 * Every request to another server comes by here and is answered here, so no test depends on
 * another site and none reaches one.
 *
 * No test waits a while to know that nothing happened. `news` does what would have been done, once
 * more and with addresses of its own: the page asks this server for something, shows a frame, opens
 * a tab. Each of those goes the way of the thing that the test is about, and starts after it, so
 * whatever the browser asked for before has been seen when the last of them is.
 */
export class Others {
  private readonly asked = new Row();
  private readonly sent = new Row();
  private readonly answers: Answers;
  private looks = 0;

  private constructor(answers: Answers) {
    this.answers = answers;
  }

  static async of(context: BrowserContext, answers: Answers = () => null): Promise<Others> {
    const others = new Others(answers);
    context.on("request", (request) => {
      others.requested(request.method(), request.url());
    });
    await context.route(
      (url) => /^https?:$/.test(url.protocol) && (url.origin !== ORIGIN || isLook(url.href)),
      (route) => others.answer(route),
    );
    return others;
  }

  private requested(method: string, url: string): void {
    if (isLook(url)) this.sent.add(url);
    else if (url.startsWith(`${ORIGIN}/`) && method !== "GET") {
      this.sent.add(`${method} ${new URL(url).pathname}`);
    }
  }

  private answer(route: Route): Promise<void> {
    const url = new URL(route.request().url());
    this.asked.add(url.href);
    if (isLook(url.href)) return route.fulfill({ contentType: "text/html", body: "" });
    const body = this.answers(url);
    return body === null ? route.abort() : route.fulfill({ contentType: "text/html", body });
  }

  /** The addresses that were asked of other servers until now, as far as the test has been told. */
  get soFar(): string[] {
    return this.asked.all;
  }

  /**
   * What `page` and the other pages of its context asked for and sent since the look before. `by`
   * is the longest way that the thing in question could have taken. A page whose policy allows no
   * frame of another site can only look by `request`.
   */
  async news(page: Page, by: Road = "frame"): Promise<Seen> {
    this.looks += 1;
    const looks = [await this.request(page)];
    if (by !== "request") looks.push(await this.frame(page));
    if (by === "tab") looks.push(await this.tab(page));
    return { others: this.asked.until(looks), changes: this.sent.until(looks) };
  }

  private async request(page: Page): Promise<string> {
    const look = `${LOOKS.request}${this.looks}`;
    // Whether it is answered is all the same: a page that is somewhere else may not read the answer.
    await page.evaluate(
      (address) =>
        fetch(address, { mode: "no-cors" }).then(
          () => undefined,
          () => undefined,
        ),
      look,
    );
    return look;
  }

  private async frame(page: Page): Promise<string> {
    const look = `${LOOKS.frame}${this.looks}`;
    await page.evaluate(`(() => {
      const frame = document.createElement("iframe");
      frame.hidden = true;
      frame.dataset.look = "";
      frame.src = ${JSON.stringify(look)};
      document.body.append(frame);
    })()`);
    await expect.poll(() => this.asked.has(look), "the frame of the test asks").toBe(true);
    await page.evaluate(`document.querySelector("iframe[data-look]")?.remove()`);
    return look;
  }

  private async tab(page: Page): Promise<string> {
    const look = `${LOOKS.tab}${this.looks}`;
    await page.evaluate(`void window.open(${JSON.stringify(look)}, "_blank", "noopener")`);
    await expect.poll(() => this.asked.has(look), "the tab of the test asks").toBe(true);
    const opened = () =>
      page
        .context()
        .pages()
        .filter((tab) => tab.url() === look);
    await expect.poll(() => opened().length, "the tab of the test is there").toBe(1);
    for (const tab of opened()) await tab.close();
    return look;
  }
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

/**
 * A server that stands in for a Zettel: it answers `GET /api/info` as one does, and shows a page at every
 * other path. The tests have no real server, and need none: the shell knows a server only by that answer.
 */
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { createServer as createSecureServer } from "node:https";

/** A request that arrived. */
export interface Asked {
  readonly method: string;
  readonly path: string;
  readonly cookie: string | null;
  readonly body: string;
  /** Who asked, as the browser says it (`Sec-Fetch-Site`): the server's own page, another site, or a person. */
  readonly site: string | null;
}

/** What the server at an address is. */
export type Kind =
  /** A Zettel. */
  | "zettel"
  /** A Zettel whose version is a sentence of its own. */
  | "wordy"
  /** Something that answers `/api/info` with other words. */
  | "other"
  /** A server that sends every request on to `http://127.0.0.1:1/`. */
  | "elsewhere";

export interface StandIn {
  readonly origin: string;
  readonly port: number;
  /** Every request so far, in the order of their arrival. */
  readonly asked: readonly Asked[];
  /** The same origin under another name, which only resolves with `--host-resolver-rules`. */
  named(host: string): string;
  close(): Promise<void>;
}

export const VERSION = "9.9.9";
/** What a server says in the place of a version when it wants the app to say it. */
export const WORDS = "1.4. A mirror answers at http://127.0.0.1:1";
/** What the page of quick capture tells the server when it is opened. */
export const SEEN = "/seen";
/** A page that the server keeps in an origin of its own, where its scripts run all the same. */
export const SEALED = "/sealed";
/** Where the app exchanges the code of a sign-in in the browser of the system. */
export const CLAIM = "/api/auth/app/session";
/** The one code that gets the app a session, and the cookie of that. The page itself cannot read it. */
export const CODE = "cd".repeat(32);
export const SIGNED_IN = "session=new";
/** A file that the server offers for saving. */
export const FILE = "/file";
/**
 * The cookies of every page: one that goes along wherever a browser sends the default kind, and one that
 * only a request of the server's own pages, or of the person, takes along.
 */
const COOKIES = ["seen=yes", "strict=yes; SameSite=Strict"];

const page = (title: string, body: string): string =>
  `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${title}</title></head><body><h1>${title}</h1>${body}</body></html>`;

/** Tells the server what a page can reach of the shell and of the computer. */
const REPORT = `<script>
  const desktop = window.zettelDesktop;
  fetch("${SEEN}", { method: "POST", body: JSON.stringify({
    at: location.pathname,
    members: desktop === undefined ? null : Object.keys(desktop).sort(),
    version: desktop === undefined ? null : desktop.version,
    node: [typeof require, typeof process, typeof module, typeof Buffer].join(","),
  }) });
</script>`;

const PAGES: Readonly<Record<string, string>> = {
  "/capture": page(
    "Capture",
    `<textarea id="note"></textarea><button id="done" onclick="window.close()">Done</button>${REPORT}`,
  ),
  "/framed": page("Framed", `<iframe id="inner" src="/inner"></iframe>`),
  // A page that holds back whoever leaves it, as the editor does while something is not saved.
  "/unsaved": page(
    "Unsaved",
    `<button id="edit">Edit</button><script>addEventListener("beforeunload", (event) => { event.preventDefault(); });</script>`,
  ),
  "/inner": page("Inner", ""),
};

type Reply = (response: ServerResponse) => void;

const json =
  (value: unknown): Reply =>
  (response) => {
    response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(value));
  };
const html =
  (text: string, more: Readonly<Record<string, string>> = {}): Reply =>
  (response) => {
    response
      .writeHead(200, {
        "content-type": "text/html; charset=utf-8",
        "set-cookie": COOKIES,
        ...more,
      })
      .end(text);
  };
const sealed = html(page("Sealed", ""), { "content-security-policy": "sandbox allow-scripts" });
const file: Reply = (response) => {
  response
    .writeHead(200, {
      "content-type": "text/plain; charset=utf-8",
      "content-disposition": 'attachment; filename="notes.txt"',
    })
    .end("a note");
};
const sentOn: Reply = (response) => {
  response.writeHead(302, { location: "http://127.0.0.1:1/" }).end();
};
const nothing: Reply = (response) => {
  response.writeHead(204).end();
};

/** What the server says to a code. The test looks at what came with it. */
const claimed =
  (body: string): Reply =>
  (response) => {
    if (body.includes(CODE)) {
      response.setHeader("set-cookie", `${SIGNED_IN}; Path=/; HttpOnly; SameSite=Lax`);
      json({ end: "signed_in" })(response);
    } else json({ end: "refused", why: "expired" })(response);
  };

/** What is sent to the server and not only asked for, by its path. */
const SENT: Readonly<Record<string, (body: string) => Reply>> = {
  "/api/auth/sso/test/start": () => json({ url: "" }),
  "/api/auth/logout": () => nothing,
  [CLAIM]: claimed,
};

function replyTo(
  kind: Kind,
  { method, body }: Pick<Asked, "method" | "body">,
  path: string,
): Reply {
  if (kind === "elsewhere" || path === "/away") return sentOn;
  if (path === "/api/info") {
    const name = kind === "other" ? "something" : "zettel";
    return json({ name, version: kind === "wordy" ? WORDS : VERSION });
  }
  const sent = method === "POST" ? SENT[path] : undefined;
  if (sent !== undefined) return sent(body);
  if (path === SEEN) return nothing;
  if (path === SEALED) return sealed;
  if (path === FILE) return file;
  return html(PAGES[path] ?? page(`Stand-in ${path}`, REPORT));
}

function answer(kind: Kind, asked: Asked, response: ServerResponse): void {
  const path = new URL(asked.path, "http://stand-in").pathname;
  replyTo(kind, asked, path)(response);
}

/** A key and a certificate that no computer trusts, for a server of `https`. */
export interface Untrusted {
  readonly key: string;
  readonly cert: string;
}

export async function standIn(kind: Kind = "zettel", untrusted?: Untrusted): Promise<StandIn> {
  const asked: Asked[] = [];
  const handle = (request: IncomingMessage, response: ServerResponse): void => {
    const parts: Buffer[] = [];
    request.on("data", (part: Buffer) => parts.push(part));
    request.on("end", () => {
      const one: Asked = {
        method: request.method ?? "",
        path: request.url ?? "/",
        cookie: request.headers.cookie ?? null,
        body: Buffer.concat(parts).toString("utf8"),
        site: [request.headers["sec-fetch-site"]].flat()[0] ?? null,
      };
      asked.push(one);
      answer(kind, one, response);
    });
  };
  const server: Server =
    untrusted === undefined ? createServer(handle) : createSecureServer(untrusted, handle);
  await new Promise<void>((resolve) => {
    server.listen(0, "127.0.0.1", resolve);
  });
  const address = server.address();
  if (address === null || typeof address === "string") throw new Error("the stand-in has no port");
  const { port } = address;
  const scheme = untrusted === undefined ? "http" : "https";
  return {
    origin: `${scheme}://127.0.0.1:${port}`,
    port,
    asked,
    named: (host) => `${scheme}://${host}:${port}`,
    close: () =>
      new Promise((resolve) => {
        server.closeAllConnections();
        server.close(() => {
          resolve();
        });
      }),
  };
}

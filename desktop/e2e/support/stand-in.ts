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
}

/** What the server at an address is. */
export type Kind =
  /** A Zettel. */
  | "zettel"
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
/** What the page of quick capture tells the server when it is opened. */
export const SEEN = "/seen";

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
  (text: string): Reply =>
  (response) => {
    response
      .writeHead(200, { "content-type": "text/html; charset=utf-8", "set-cookie": "seen=yes" })
      .end(text);
  };
const sentOn: Reply = (response) => {
  response.writeHead(302, { location: "http://127.0.0.1:1/" }).end();
};
const nothing: Reply = (response) => {
  response.writeHead(204).end();
};

function replyTo(kind: Kind, method: string, path: string): Reply {
  if (kind === "elsewhere" || path === "/away") return sentOn;
  if (path === "/api/info") {
    return json({ name: kind === "zettel" ? "zettel" : "something", version: VERSION });
  }
  if (path === "/api/auth/sso/test/start" && method === "POST") return json({ url: "" });
  if (path === "/api/auth/logout" && method === "POST") return nothing;
  if (path === SEEN) return nothing;
  return html(PAGES[path] ?? page(`Stand-in ${path}`, REPORT));
}

function answer(kind: Kind, request: IncomingMessage, response: ServerResponse): void {
  const path = new URL(request.url ?? "/", "http://stand-in").pathname;
  replyTo(kind, request.method ?? "", path)(response);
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
      asked.push({
        method: request.method ?? "",
        path: request.url ?? "",
        cookie: request.headers.cookie ?? null,
        body: Buffer.concat(parts).toString("utf8"),
      });
      answer(kind, request, response);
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

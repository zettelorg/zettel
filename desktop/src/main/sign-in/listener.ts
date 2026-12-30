/**
 * Where the browser of the system brings the answer of a sign-in: a server on this computer, for that one
 * answer. It is on 127.0.0.1 and on nothing else, on a port that the system chose, and only while somebody
 * is on their way through the browser (RFC 8252, 7.3).
 *
 * Every program on this computer and every page in the browser can send something here. So whatever has not
 * the `state` of this sign-in is told that there is nothing, and the app goes on waiting: it would otherwise
 * end for anybody who asks first, or sign somebody in to an account that is not theirs.
 */
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";

import { isHex, same } from "./secrets.ts";

const HERE = "127.0.0.1";
/** Longer than any answer, and than what a browser says of itself. */
const LONGEST_ASKING = 16 * 1024;
/** How long somebody who has connected may take to say what they want. */
const PATIENCE_MS = 10_000;

/** What the browser brought. */
export type Told =
  | { readonly kind: "code"; readonly code: string }
  | { readonly kind: "error"; readonly why: string };

export interface Listener {
  readonly port: number;
  /** Nobody listens from now on, and whoever is connected is cut off. */
  close(): void;
}

const PAGE = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<title>Zettel</title>
<style>
:root { color-scheme: light dark }
body { max-width: 26rem; margin: 15vh auto 0; padding: 0 1rem; font: 1rem/1.5 system-ui, sans-serif }
h1 { font-size: 1.25rem }
</style>
</head>
<body><main><h1>Go back to the Zettel app</h1><p>It goes on by itself. You can close this tab.</p></main></body>
</html>
`;

/** The page has nothing but its own words, and tells nobody where it is: a code was in its address. */
const HEADERS = {
  "content-type": "text/html; charset=utf-8",
  "content-security-policy":
    "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  "referrer-policy": "no-referrer",
  "x-content-type-options": "nosniff",
  "cache-control": "no-store",
  connection: "close",
};

/** A parameter that is there once. A second one could be read in another way elsewhere. */
function once(search: URLSearchParams, name: string): string | null {
  const [value, ...more] = search.getAll(name);
  return value === undefined || more.length > 0 ? null : value;
}

/** What somebody brought to `/` here, if it is the answer that this `state` is for. */
export function toldBy(
  asked: Pick<IncomingMessage, "method" | "url"> & { readonly host: string | undefined },
  { port, state }: { readonly port: number; readonly state: string },
): Told | null {
  // Another name for this computer is one that somebody's page made lead here.
  const here = `${HERE}:${String(port)}`;
  if (asked.method !== "GET" || asked.host !== here) return null;
  const target = asked.url ?? "";
  if (!URL.canParse(target, `http://${here}`)) return null;
  const { origin, pathname, searchParams } = new URL(target, `http://${here}`);
  if (origin !== `http://${here}` || pathname !== "/") return null;
  if (!same(once(searchParams, "state") ?? "", state)) return null;
  const [code, why] = [once(searchParams, "code"), once(searchParams, "error")];
  if (searchParams.has("code") && searchParams.has("error")) return null;
  if (why !== null) return { kind: "error", why };
  return code !== null && isHex(code) ? { kind: "code", code } : null;
}

/** Listens until the answer for `state` has come, which it tells once, or until it is closed. */
export function listen(state: string, tell: (told: Told) => void): Promise<Listener> {
  let port = 0;
  let open = true;
  const answer = (request: IncomingMessage, response: ServerResponse): void => {
    const { method, url } = request;
    const told = open ? toldBy({ method, url, host: request.headers.host }, { port, state }) : null;
    if (told === null) {
      response.writeHead(404, { "content-type": "text/plain", connection: "close" }).end();
      return;
    }
    // One answer: nobody else is let in, and the browser still gets its page.
    open = false;
    server.close();
    response.writeHead(200, HEADERS).end(PAGE);
    tell(told);
  };
  const server = createServer(
    {
      maxHeaderSize: LONGEST_ASKING,
      headersTimeout: PATIENCE_MS,
      requestTimeout: PATIENCE_MS,
    },
    answer,
  );
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen({ host: HERE, port: 0, exclusive: true }, () => {
      const at = server.address();
      if (at === null || typeof at === "string") {
        server.close();
        reject(new Error("the system gave no port"));
        return;
      }
      ({ port } = at);
      resolve({
        port,
        close: () => {
          open = false;
          server.close();
          server.closeAllConnections();
        },
      });
    });
  });
}

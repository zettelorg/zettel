import {
  createServer,
  request as ask,
  type IncomingHttpHeaders,
  type IncomingMessage,
} from "node:http";
import { connect, type AddressInfo, type Socket } from "node:net";

import { ORIGIN } from "./app.ts";

/**
 * A line between the browser and the server on which answers can be late: a proxy in the test's
 * own process. A page opened at its `origin` talks to the server under test through it, and the
 * answer to a request that `hold` names stays on its way for as long as the test says, as on a
 * slow line. What the server did, it did at once; the browser hears of it later, or never, if it
 * has given the request up by then.
 */
export interface SlowProxy {
  /** Where a browser finds the server through this proxy. */
  origin: string;
  /**
   * Holds the answers to `POST path` for `ms` from now on, the next `count` of them. A new call
   * for the same path replaces the rule; answers that are held already stay held.
   */
  hold: (path: string, ms: number, count?: number) => void;
  /** How many answers are being held right now. */
  holding: () => number;
  /** Done when no answer is held any more: each was passed on, or its request was given up. */
  quiet: () => Promise<void>;
  close: () => Promise<void>;
}

const server = new URL(ORIGIN);

/** The headers of a request as the server expects them from a page of its own address. */
function forwarded(headers: IncomingHttpHeaders, own: string): IncomingHttpHeaders {
  return {
    ...headers,
    host: server.host,
    ...(headers.origin === own && { origin: ORIGIN }),
  };
}

/** A request as text, for a connection that goes on as something other than HTTP. */
function asText(request: IncomingMessage, headers: IncomingHttpHeaders): string {
  const lines = [`${request.method ?? "GET"} ${request.url ?? "/"} HTTP/1.1`];
  for (const [name, value] of Object.entries(headers)) {
    for (const one of [value].flat()) if (one !== undefined) lines.push(`${name}: ${one}`);
  }
  return `${lines.join("\r\n")}\r\n\r\n`;
}

export async function slowProxy(): Promise<SlowProxy> {
  const rules = new Map<string, { ms: number; left: number }>();
  let held = 0;
  let whenQuiet: (() => void)[] = [];
  let origin = "";
  /** Every connection, to end them all: one that became a socket of a workspace ends no other way. */
  const open = new Set<Socket>();
  const track = (socket: Socket) => {
    open.add(socket);
    socket.once("close", () => open.delete(socket));
  };

  const release = () => {
    held -= 1;
    if (held > 0) return;
    for (const done of whenQuiet) done();
    whenQuiet = [];
  };

  /** How long the answer to this request is held. */
  const waitFor = (request: IncomingMessage): number => {
    const rule = request.method === "POST" ? rules.get(request.url ?? "") : undefined;
    if (rule === undefined || rule.left <= 0) return 0;
    rule.left -= 1;
    return rule.ms;
  };

  const proxy = createServer((request, response) => {
    const wait = waitFor(request);
    const sent = ask(
      {
        hostname: server.hostname,
        port: server.port,
        method: request.method,
        path: request.url,
        headers: forwarded(request.headers, origin),
      },
      (answer) => {
        const pass = () => {
          response.writeHead(answer.statusCode ?? 502, answer.headers);
          answer.pipe(response);
        };
        if (wait === 0) {
          pass();
          return;
        }
        held += 1;
        const timer = setTimeout(() => {
          response.off("close", givenUp);
          pass();
          release();
        }, wait);
        // The browser has given the request up: its answer is nobody's any more.
        const givenUp = () => {
          clearTimeout(timer);
          answer.resume();
          release();
        };
        response.once("close", givenUp);
      },
    );
    sent.on("error", () => response.destroy());
    request.pipe(sent);
  });

  // The socket of a workspace: passed on as it is, in both directions.
  proxy.on("upgrade", (request, socket, head) => {
    const onward = connect(Number(server.port), server.hostname, () => {
      track(onward);
      onward.write(asText(request, forwarded(request.headers, origin)));
      onward.write(head);
      socket.pipe(onward);
      onward.pipe(socket);
    });
    onward.on("error", () => socket.destroy());
    socket.on("error", () => onward.destroy());
  });

  proxy.on("connection", track);
  await new Promise<void>((resolve) => {
    proxy.listen(0, resolve);
  });
  const { port }: AddressInfo = addressOf(proxy.address());
  origin = `http://localhost:${port}`;

  return {
    origin,
    hold: (path, ms, count = Infinity) => {
      rules.set(path, { ms, left: count });
    },
    holding: () => held,
    quiet: () =>
      held === 0
        ? Promise.resolve()
        : new Promise<void>((resolve) => {
            whenQuiet.push(resolve);
          }),
    close: () =>
      new Promise<void>((resolve) => {
        proxy.close(() => {
          resolve();
        });
        for (const socket of open) socket.destroy();
      }),
  };
}

function addressOf(address: AddressInfo | string | null): AddressInfo {
  if (address === null || typeof address === "string") throw new Error("the proxy has no port");
  return address;
}

import {
  createServer,
  request as ask,
  type IncomingHttpHeaders,
  type IncomingMessage,
  type ServerResponse,
} from "node:http";
import type { Duplex } from "node:stream";
import { connect, type AddressInfo, type Socket } from "node:net";

import { ORIGIN } from "./app.ts";

/**
 * A line between the browser and the server on which answers can be late: a proxy in the test's
 * own process. A page opened at its `origin` talks to the server under test through it, and the
 * answer to a request that `hold` names stays on its way for as long as the test says, as on a
 * slow line. What the server did, it did at once; the browser hears of it later, or never, if it
 * has given the request up by then.
 *
 * It can also break: the connection of a request that `cut` names ends once the server has done what it
 * asks for, and nothing of the answer arrives.
 *
 * And it can be the server with a page that has lost the headers which say what that page may do
 * (`unlock`): what a test says those headers hold is seen to happen without them, in the same browser.
 */
export interface SlowProxy {
  /** Where a browser finds the server through this proxy. */
  origin: string;
  /**
   * Holds the answers to `POST path` for `ms` from now on, the next `count` of them. A new call
   * for the same path replaces the rule; answers that are held already stay held.
   */
  hold: (path: string, ms: number, count?: number) => void;
  /** Breaks the connection of the next request that changes something, to an address that ends with `path`. */
  cut: (path: string) => void;
  /** From now on a page whose address begins with `path` comes without the headers that lock it. */
  unlock: (path: string) => void;
  /** How often such a request has come so far. */
  times: (path: string) => number;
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

/** The answers that are held right now, and whoever waits for there to be none. */
class Held {
  #count = 0;
  #waiting: (() => void)[] = [];

  count = (): number => this.#count;

  add(): void {
    this.#count += 1;
  }

  done(): void {
    this.#count -= 1;
    if (this.#count > 0) return;
    for (const tell of this.#waiting.splice(0)) tell();
  }

  quiet = (): Promise<void> =>
    this.#count === 0
      ? Promise.resolve()
      : new Promise<void>((resolve) => {
          this.#waiting.push(resolve);
        });
}

/** Which answers are held, and for how long. */
class Rules {
  readonly #rules = new Map<string, { ms: number; left: number }>();

  hold = (path: string, ms: number, count = Infinity): void => {
    this.#rules.set(path, { ms, left: count });
  };

  /** How long the answer to this request is held. Asking uses the rule up by one. */
  waitFor(request: IncomingMessage): number {
    const rule = request.method === "POST" ? this.#rules.get(request.url ?? "") : undefined;
    if (rule === undefined || rule.left <= 0) return 0;
    rule.left -= 1;
    return rule.ms;
  }
}

/** Which connection breaks, and every address that a change was sent to. */
class Breaks {
  readonly #came: string[] = [];
  #next: string | null = null;

  cut = (path: string): void => {
    this.#next = path;
  };

  times = (path: string): number => this.#came.filter((url) => url.endsWith(path)).length;

  /** Notes a request, and says whether its connection is the one to break. */
  note({ method, url = "" }: IncomingMessage): boolean {
    if (method === "GET") return false;
    this.#came.push(url);
    if (this.#next === null || !url.endsWith(this.#next)) return false;
    this.#next = null;
    return true;
  }
}

/** The headers by which the server says what a page of its own may do, load and reach. */
const LOCKS = ["content-security-policy", "connection-allowlist", "permissions-policy"];

/** Which pages come without those headers. */
class Unlocked {
  readonly #paths: string[] = [];

  unlock = (path: string): void => {
    this.#paths.push(path);
  };

  /** The headers of an answer as a browser at `own` gets them. */
  headersOf(
    { url = "" }: IncomingMessage,
    headers: IncomingHttpHeaders,
    own: string,
  ): IncomingHttpHeaders {
    if (this.#paths.some((path) => url.startsWith(path))) {
      return Object.fromEntries(Object.entries(headers).filter(([name]) => !LOCKS.includes(name)));
    }
    // The policy of a page names the server by its address, as for the one page that it may frame.
    // For a page that is read here, that address is this one.
    const policy = headers["content-security-policy"];
    if (typeof policy !== "string") return headers;
    return { ...headers, "content-security-policy": policy.replaceAll(ORIGIN, own) };
  }
}

/** Passes the server's answer on to the browser, after `wait`, unless the browser has gone by then. */
function passOn(
  answer: IncomingMessage,
  response: ServerResponse,
  wait: number,
  held: Held,
  headers: IncomingHttpHeaders,
): void {
  const pass = () => {
    response.writeHead(answer.statusCode ?? 502, headers);
    answer.pipe(response);
  };
  if (wait === 0) {
    pass();
    return;
  }
  held.add();
  // The browser has given the request up: its answer is nobody's any more.
  const givenUp = () => {
    clearTimeout(timer);
    answer.resume();
    held.done();
  };
  const timer = setTimeout(() => {
    response.off("close", givenUp);
    pass();
    held.done();
  }, wait);
  response.once("close", givenUp);
}

/** The socket of a workspace: passed on as it is, in both directions. */
function tunnel(
  request: IncomingMessage,
  socket: Duplex,
  head: Buffer,
  own: string,
  track: (socket: Socket) => void,
): void {
  const onward = connect(Number(server.port), server.hostname, () => {
    track(onward);
    onward.write(asText(request, forwarded(request.headers, own)));
    onward.write(head);
    socket.pipe(onward);
    onward.pipe(socket);
  });
  onward.on("error", () => socket.destroy());
  socket.on("error", () => onward.destroy());
}

export async function slowProxy(): Promise<SlowProxy> {
  const rules = new Rules();
  const held = new Held();
  const breaks = new Breaks();
  const unlocked = new Unlocked();
  let origin = "";
  /** Every connection, to end them all: one that became a socket of a workspace ends no other way. */
  const open = new Set<Socket>();
  const track = (socket: Socket) => {
    open.add(socket);
    socket.once("close", () => open.delete(socket));
  };

  const proxy = createServer((request, response) => {
    const wait = rules.waitFor(request);
    const isCut = breaks.note(request);
    const sent = ask(
      {
        hostname: server.hostname,
        port: server.port,
        method: request.method,
        path: request.url,
        headers: forwarded(request.headers, origin),
      },
      (answer) => {
        if (isCut) request.socket.destroy();
        else
          passOn(answer, response, wait, held, unlocked.headersOf(request, answer.headers, origin));
      },
    );
    sent.on("error", () => response.destroy());
    request.pipe(sent);
  });
  proxy.on("upgrade", (request, socket, head) => {
    tunnel(request, socket, head, origin, track);
  });
  proxy.on("connection", track);
  await new Promise<void>((resolve) => {
    proxy.listen(0, resolve);
  });
  origin = `http://localhost:${addressOf(proxy.address()).port}`;

  return {
    origin,
    hold: rules.hold,
    cut: breaks.cut,
    unlock: unlocked.unlock,
    times: breaks.times,
    holding: held.count,
    quiet: held.quiet,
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

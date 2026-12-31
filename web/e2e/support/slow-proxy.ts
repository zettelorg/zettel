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
 * answer to a request that `hold` names stays on its way until the test lets it go, as on a slow
 * line. What the server did, it did at once; the browser hears of it later, or never, if it has
 * given the request up by then.
 *
 * It can also break: the connection of a request that `cut` names ends once the server has done what it
 * asks for, and nothing of the answer arrives. Or the server is gone for some requests: one that `lose`
 * names never gets there. A route of Playwright's cannot say that: what a page sends in the moment it goes
 * is sent by the browser itself, past every route, and arrives.
 *
 * And it can be the server with a page that has lost the headers which say what that page may do
 * (`unlock`): what a test says those headers hold is seen to happen without them, in the same browser.
 */
export interface SlowProxy {
  /** Where a browser finds the server through this proxy. */
  origin: string;
  /**
   * Holds the answers to `POST path` from now on, the next `count` of them, until `letGo`. A new
   * call for the same path replaces the rule; answers that are held already stay held.
   */
  hold: (path: string, count?: number) => void;
  /** Passes on every answer that is held, and holds none from now on. */
  letGo: () => void;
  /** Breaks the connection of the next request that changes something, to an address that ends with `path`. */
  cut: (path: string) => void;
  /** No request that changes something, to an address that ends with `path`, arrives until `find`. */
  lose: (path: string) => void;
  /** Whatever is sent arrives again. */
  find: () => void;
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
  /** How to pass each of them on. */
  readonly #held = new Set<() => void>();
  #waiting: (() => void)[] = [];

  count = (): number => this.#held.size;

  add(pass: () => void): void {
    this.#held.add(pass);
  }

  /** It was passed on, or its request was given up. */
  done(pass: () => void): void {
    this.#held.delete(pass);
    if (this.#held.size > 0) return;
    for (const tell of this.#waiting.splice(0)) tell();
  }

  letGo = (): void => {
    for (const pass of [...this.#held]) pass();
  };

  quiet = (): Promise<void> =>
    this.#held.size === 0
      ? Promise.resolve()
      : new Promise<void>((resolve) => {
          this.#waiting.push(resolve);
        });
}

/** Which answers are held: how many more, by the path they answer. */
class Rules {
  readonly #left = new Map<string, number>();

  hold = (path: string, count = Infinity): void => {
    this.#left.set(path, count);
  };

  none = (): void => {
    this.#left.clear();
  };

  /** Whether the answer to this request is held. Asking uses the rule up by one. */
  holds(request: IncomingMessage): boolean {
    const path = request.url ?? "";
    const left = request.method === "POST" ? (this.#left.get(path) ?? 0) : 0;
    if (left <= 0) return false;
    this.#left.set(path, left - 1);
    return true;
  }
}

/** What becomes of a request: it is answered, its answer is lost, or it never arrives. */
type Fate = "answered" | "cut" | "lost";

/** Which connection breaks, and every address that a change was sent to. */
class Breaks {
  readonly #came: string[] = [];
  readonly #lost = new Set<string>();
  #next: string | null = null;

  cut = (path: string): void => {
    this.#next = path;
  };

  lose = (path: string): void => {
    this.#lost.add(path);
  };

  find = (): void => {
    this.#lost.clear();
  };

  times = (path: string): number => this.#came.filter((url) => url.endsWith(path)).length;

  /** Notes a request, and says what becomes of it. */
  note({ method, url = "" }: IncomingMessage): Fate {
    if (method === "GET") return "answered";
    this.#came.push(url);
    if ([...this.#lost].some((path) => url.endsWith(path))) return "lost";
    if (this.#next === null || !url.endsWith(this.#next)) return "answered";
    this.#next = null;
    return "cut";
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

/**
 * Passes the server's answer on to the browser: at once, or when the test lets it go if it `waits`,
 * unless the browser has gone by then.
 */
function passOn(
  answer: IncomingMessage,
  response: ServerResponse,
  waits: boolean,
  held: Held,
  headers: IncomingHttpHeaders,
): void {
  const pass = () => {
    response.writeHead(answer.statusCode ?? 502, headers);
    answer.pipe(response);
  };
  if (!waits) {
    pass();
    return;
  }
  // The browser gave the request up before the server answered: nobody waits for this one.
  if (response.destroyed) {
    answer.resume();
    return;
  }
  // The browser has given the request up: its answer is nobody's any more.
  const givenUp = () => {
    answer.resume();
    held.done(late);
  };
  const late = () => {
    response.off("close", givenUp);
    pass();
    held.done(late);
  };
  held.add(late);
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
    const fate = breaks.note(request);
    if (fate === "lost") {
      request.socket.destroy();
      return;
    }
    const waits = rules.holds(request);
    const sent = ask(
      {
        hostname: server.hostname,
        port: server.port,
        method: request.method,
        path: request.url,
        headers: forwarded(request.headers, origin),
      },
      (answer) => {
        if (fate === "cut") request.socket.destroy();
        else
          passOn(
            answer,
            response,
            waits,
            held,
            unlocked.headersOf(request, answer.headers, origin),
          );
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
    letGo: () => {
      rules.none();
      held.letGo();
    },
    cut: breaks.cut,
    lose: breaks.lose,
    find: breaks.find,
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

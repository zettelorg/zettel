/**
 * The address of a Zettel server: what somebody typed, and what became of it once something answered there.
 *
 * `ServerAddress` is the only thing a window is opened for. Two functions make one: `check`, which asks the
 * address whether it is a Zettel, and `remembered`, which reads back what `check` once made and this app
 * wrote down.
 */
import { holds } from "../shared/own.ts";
import type { Refusal } from "../shared/picker.ts";

/** This machine itself, where plain HTTP crosses no network. */
const LOOPBACK = /^(?:localhost|127(?:\.\d{1,3}){3}|\[::1\])$/;

export function isLoopback(hostname: string): boolean {
  return LOOPBACK.test(hostname);
}

const WEB: ReadonlySet<string> = new Set(["http:", "https:"]);
/** The answer of `/api/info` is a few lines. Nothing longer is read. */
const LONGEST_ANSWER = 64 * 1024;
const LONGEST_VERSION = 64;
/** How long an address has to answer. */
export const PATIENCE_MS = 10_000;

/** An address as it was typed, read as the place of a server. Nothing has been asked there yet. */
export class TypedAddress {
  readonly #url: URL;

  private constructor(url: URL) {
    this.#url = url;
  }

  get origin(): string {
    return this.#url.origin;
  }

  /** The same host with `https`, if this is `http` on its usual port: where a server may send a browser. */
  get withHttps(): TypedAddress | null {
    if (this.#url.protocol !== "http:" || this.#url.port !== "") return null;
    return new TypedAddress(new URL(`https://${this.#url.host}`));
  }

  /** Reads `notes.example.org`, `https://notes.example.org/w/family` and the like. */
  static read(raw: string): TypedAddress | Refusal {
    const typed = raw.trim();
    if (typed === "") return "empty";
    // Without a scheme it is a name, and the name of a server is asked for with `https`.
    const address = typed.includes("://") ? typed : `https://${typed}`;
    if (!URL.canParse(address)) return "not_an_address";
    const url = new URL(address);
    if (!WEB.has(url.protocol)) return "scheme";
    if (url.username !== "" || url.password !== "") return "credentials";
    return url.hostname === "" ? "not_an_address" : new TypedAddress(url);
  }
}

/** What an address answered, as far as the check reads it. */
export type Answer =
  /** It sends the browser to another address, which was not followed. */
  | { readonly kind: "sent_on" }
  /** `body` is `null` when it is longer than was asked for. */
  | { readonly kind: "answered"; readonly status: number; readonly body: string | null };

/** What is asked: an address, how much of its answer is read at most, and how long it has. */
export interface Question {
  readonly url: string;
  readonly longest: number;
  readonly signal: AbortSignal;
}

/** Asks an address, without cookies and without following where it sends the browser. */
export type Ask = (question: Question) => Promise<Answer>;

/**
 * A version as a Zettel writes it: numbers with dots between them, and perhaps a stroke and what follows
 * it, as in `1.4.0` and `0.2.0-main.57`. The screen that chooses a server shows it in a sentence of its
 * own before the person has said yes, so it is nothing that reads as more of that sentence: no space, no
 * stop at its end, no other address.
 */
const A_VERSION = /^\d+(?:\.\d+)*(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?$/;

/** The version of a server. Only `read` makes one. */
export class ServerVersion {
  readonly text: string;

  private constructor(text: string) {
    this.text = text;
  }

  static read(raw: string): ServerVersion | null {
    return raw.length <= LONGEST_VERSION && A_VERSION.test(raw) ? new ServerVersion(raw) : null;
  }
}

/** A server that answered as a Zettel. `version` is `null` for one that does not say it as a version. */
export interface Found {
  readonly address: ServerAddress;
  readonly version: ServerVersion | null;
}

/** What the answer of `/api/info` says, if a Zettel wrote it. */
export function infoOf(answer: string): Pick<Found, "version"> | null {
  let info: unknown;
  try {
    info = JSON.parse(answer);
  } catch {
    return null;
  }
  if (typeof info !== "object" || info === null || !("name" in info && "version" in info)) {
    return null;
  }
  const { name, version } = info;
  if (name !== "zettel" || typeof version !== "string") return null;
  return { version: ServerVersion.read(version) };
}

/** What a failed request says about why. The words are Chromium's. */
function whyFailed(error: unknown): Refusal {
  const said = error instanceof Error ? error.message : "";
  if (said.includes("ERR_CERT")) return "certificate";
  // No certificate was ever shown: whatever answers there does not speak `https`.
  return /ERR_(?:SSL|BAD_SSL)/.test(said) ? "no_https" : "unreachable";
}

export class ServerAddress {
  readonly #origin: string;

  private constructor(origin: string) {
    this.#origin = origin;
  }

  get origin(): string {
    return this.#origin;
  }

  /** Plain `http` to another machine: whoever is on the way can read and change what is sent. */
  get plain(): boolean {
    const url = new URL(this.#origin);
    return url.protocol === "http:" && !isLoopback(url.hostname);
  }

  /**
   * Whether an address is a page of this server. An address of `blob:` is none: it has the origin of the
   * page that made it, and is whatever that page put together.
   */
  holds(address: string): boolean {
    return holds(this.#origin, address);
  }

  /** Asks one address whether it is a Zettel. */
  static async #probe(typed: TypedAddress, ask: Ask): Promise<Found | Refusal> {
    let answer: Answer;
    try {
      answer = await ask({
        url: `${typed.origin}/api/info`,
        longest: LONGEST_ANSWER,
        signal: AbortSignal.timeout(PATIENCE_MS),
      });
    } catch (error) {
      return whyFailed(error);
    }
    if (answer.kind === "sent_on") return "elsewhere";
    if (answer.status >= 300 && answer.status < 400) return "elsewhere";
    if (answer.status !== 200 || answer.body === null) return "not_zettel";
    const info = infoOf(answer.body);
    if (info === null) return "not_zettel";
    return { address: new ServerAddress(typed.origin), version: info.version };
  }

  /**
   * Asks the address whether it is a Zettel: `GET /api/info` has to answer with the name `zettel`. A server
   * that sends `http` on to somewhere is asked once more with `https`, at the same host.
   */
  static async check(typed: TypedAddress, ask: Ask): Promise<Found | Refusal> {
    const found = await ServerAddress.#probe(typed, ask);
    const secure = typed.withHttps;
    if (found !== "elsewhere" || secure === null) return found;
    const again = await ServerAddress.#probe(secure, ask);
    // A certificate that is not trusted is what stands in the way then, and not where the server sends.
    return typeof again === "string" && again !== "certificate" ? "elsewhere" : again;
  }

  /** Reads an address that this app wrote down after a check. Anything else in its place is refused. */
  static remembered(origin: unknown): ServerAddress | null {
    if (typeof origin !== "string") return null;
    const typed = TypedAddress.read(origin);
    return typeof typed !== "string" && typed.origin === origin ? new ServerAddress(origin) : null;
  }
}

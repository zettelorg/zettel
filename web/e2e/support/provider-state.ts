import { createHash, createPrivateKey, createPublicKey, randomBytes, sign } from "node:crypto";

/** What the provider of `provider.ts` knows and keeps. */

/** Somebody the provider knows. Its sign-in page has one button for each, named by `name`. */
interface Known {
  name: string;
  email: string;
  groups: readonly string[];
}

/** Ana and Cy get accounts in the tests. Sam and those after him are known to the provider and to nobody else. */
export const known = {
  ana: { name: "Ana", email: "ana@sso.example.org", groups: [] },
  cy: { name: "Cy", email: "cy@sso.example.org", groups: [] },
  sam: { name: "Sam", email: "sam@sso.example.org", groups: [] },
  dee: { name: "Dee", email: "dee@sso.example.org", groups: [] },
  eve: { name: "Eve", email: "eve@sso.example.org", groups: [] },
  finn: { name: "Finn", email: "finn@sso.example.org", groups: [] },
  gil: { name: "Gil", email: "gil@sso.example.org", groups: [] },
} as const satisfies Record<string, Known>;

export type Who = keyof typeof known;

export const everyone: readonly Who[] = ["ana", "cy", "sam", "dee", "eve", "finn", "gil"];
export const readWho = (text: string | null): Who | null =>
  everyone.find((who) => who === text) ?? null;

/** What a sign-in asked for, kept here from the first request to the last. */
export interface Attempt {
  state: string;
  nonce: string;
  challenge: string;
}

/** Somebody the provider has logged in, in one browser. Its cookie holds the key to this. */
export interface Session {
  who: Who;
  /** The provider's own name for the session, which its tokens carry. */
  sid: string;
  /** When the person logged in here, in seconds. */
  since: number;
}

export interface Grant extends Attempt {
  session: Session;
}

export const random = () => randomBytes(16).toString("hex");
const encode = (value: object) => Buffer.from(JSON.stringify(value)).toString("base64url");
export const seconds = () => Math.floor(Date.now() / 1000);

/** What one running provider keeps: its key, and who is on the way through it or logged in. */
export interface State {
  /** Signs a token of this `typ` with the provider's key. */
  token: (type: string, claims: object) => string;
  /** The public half of that key, as the provider publishes it. */
  keys: object;
  attempts: Map<string, Attempt>;
  grants: Map<string, Grant>;
  /** The browsers the provider knows somebody in, by the key in their cookie. */
  sessions: Map<string, Session>;
  /** For whoever asks about somebody again: see `refresh`. */
  refreshes: Map<string, Session>;
  /** Whoever was deactivated. */
  gone: Set<Who>;
  /** Who is in which groups by now, if that was changed. */
  groups: Map<Who, readonly string[]>;
}

/** The bytes before an Ed25519 seed in a private key (RFC 8410). */
const BEFORE_THE_SEED = Buffer.from("302e020100300506032b657004220420", "hex");

/**
 * The key that the provider signs with: the same in every run, and no secret. After a failure the
 * tests go on in a new process, with a new provider. The server has read the keys a moment ago by
 * then, and does not read them again so soon, so another key would fail the tests after it as well.
 */
function testKey() {
  const seed = createHash("sha256").update("the key of the provider in the browser tests").digest();
  const der = Buffer.concat([BEFORE_THE_SEED, seed]);
  const privateKey = createPrivateKey({ key: der, format: "der", type: "pkcs8" });
  return { privateKey, publicKey: createPublicKey(privateKey), kid: "key-of-the-browser-tests" };
}

/** A provider's own state, with the signing key that is the same in every run: see `testKey`. */
export function newState(): State {
  const { publicKey, privateKey, kid } = testKey();
  return {
    token: (type, claims) => {
      const content = `${encode({ alg: "EdDSA", typ: type, kid })}.${encode(claims)}`;
      return `${content}.${sign(null, Buffer.from(content), privateKey).toString("base64url")}`;
    },
    keys: { keys: [{ ...publicKey.export({ format: "jwk" }), kid, alg: "EdDSA", use: "sig" }] },
    attempts: new Map(),
    grants: new Map(),
    sessions: new Map(),
    refreshes: new Map(),
    gone: new Set(),
    groups: new Map(),
  };
}

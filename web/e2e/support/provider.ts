import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { text } from "node:stream/consumers";

import { expect, type Page } from "@playwright/test";

import { ORIGIN } from "./app.ts";

/** One of the server's settings, which the test's own process is started with as well. */
function setting(name: string): string {
  const value = process.env[name] ?? "";
  if (value === "") throw new Error(`${name} is not set: see web/e2e/sso.env`);
  return value;
}

/**
 * A small OpenID Connect provider for the browser tests, standing in for authentik. It runs in the
 * test's own process on a loopback address, which is the one place the server takes plain HTTP
 * from a provider. Who it is comes from the settings the server under test was started with
 * (`web/e2e/sso.env`), so the two cannot disagree.
 */
export const ISSUER = setting("ZETTEL_OIDC_ISSUER");
/** What the server calls the provider on its buttons. */
export const NAME = setting("ZETTEL_OIDC_NAME");
const CLIENT_ID = setting("ZETTEL_OIDC_CLIENT_ID");
const CLIENT_SECRET = setting("ZETTEL_OIDC_CLIENT_SECRET");
const CALLBACK = `${ORIGIN}/api/auth/sso/oidc/callback`;
const BACK_CHANNEL = `${ORIGIN}/api/auth/sso/oidc/logout`;
const LOGOUT_EVENT = "http://schemas.openid.net/event/backchannel-logout";

/** Somebody the provider knows. Its sign-in page has one button for each, named by `name`. */
interface Known {
  name: string;
  email: string;
  groups: readonly string[];
}

/** Ana and Cy get accounts in the tests. Sam is known to the provider and to nobody else. */
export const known = {
  ana: { name: "Ana", email: "ana@sso.example.org", groups: [] },
  cy: { name: "Cy", email: "cy@sso.example.org", groups: [] },
  sam: { name: "Sam", email: "sam@sso.example.org", groups: [] },
} as const satisfies Record<string, Known>;

export type Who = keyof typeof known;

const everyone: readonly Who[] = ["ana", "cy", "sam"];
const readWho = (text: string | null): Who | null => everyone.find((who) => who === text) ?? null;

/** What a sign-in asked for, kept here from the first request to the last. */
interface Attempt {
  state: string;
  nonce: string;
  challenge: string;
}

/** Somebody the provider has logged in, in one browser. Its cookie holds the key to this. */
interface Session {
  who: Who;
  /** The provider's own name for the session, which its tokens carry. */
  sid: string;
  /** When the person logged in here, in seconds. */
  since: number;
}

interface Grant extends Attempt {
  session: Session;
}

const COOKIE = "test_provider_session";

/** The key of the provider's session in this browser, from its cookie. */
function sessionKey(request: IncomingMessage): string {
  const cookies = (request.headers.cookie ?? "").split("; ");
  return cookies.find((cookie) => cookie.startsWith(`${COOKIE}=`))?.slice(COOKIE.length + 1) ?? "";
}

/** Whether a login is too old for what was asked: `max_age` is in seconds, and may be absent. */
function tooOld({ since }: Session, maxAge: string | null): boolean {
  return maxAge !== null && seconds() - since > Number(maxAge);
}

const random = () => randomBytes(16).toString("hex");
const encode = (value: object) => Buffer.from(JSON.stringify(value)).toString("base64url");
const seconds = () => Math.floor(Date.now() / 1000);

type Handler = (request: IncomingMessage, response: ServerResponse, url: URL) => Promise<void>;

function send(response: ServerResponse, status: number, type: string, body: string): void {
  response.writeHead(status, { "Content-Type": type, "Cache-Control": "no-store" });
  response.end(body);
}

const sendJson = (response: ServerResponse, status: number, body: object) => {
  send(response, status, "application/json", JSON.stringify(body));
};

const sendPage = (response: ServerResponse, title: string, body: string) => {
  const page = `<!doctype html><html lang="en"><title>${title}</title><main><h1>${title}</h1>${body}</main></html>`;
  send(response, 200, "text/html; charset=utf-8", page);
};

const readForm = async (request: IncomingMessage) => new URLSearchParams(await text(request));

/** The secret a client proves itself with, from the header or from the form. */
function clientSecret(request: IncomingMessage, form: URLSearchParams): string | null {
  const [scheme, encoded] = (request.headers.authorization ?? "").split(" ");
  if (scheme !== "Basic" || encoded === undefined) return form.get("client_secret");
  const [, secret] = Buffer.from(encoded, "base64").toString("utf8").split(":");
  return secret === undefined ? null : decodeURIComponent(secret);
}

export interface Provider {
  /**
   * What the provider does when somebody signs out there: it forgets them, and tells Zettel,
   * server to server. The answer is Zettel's status, the worst of them if there were several.
   */
  signOut(who: Who): Promise<number>;
  stop(): Promise<void>;
}

/** Starts the provider with a signing key made for this run. */
export async function startProvider(): Promise<Provider> {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const kid = random();
  const attempts = new Map<string, Attempt>();
  const grants = new Map<string, Grant>();
  /** The browsers the provider knows somebody in, by the key in their cookie. */
  const sessions = new Map<string, Session>();

  /** Sends the browser back to Zettel with a code for this person, as after a login. */
  const sendBack = (response: ServerResponse, attempt: Attempt, session: Session, key: string) => {
    const code = random();
    grants.set(code, { ...attempt, session });
    const back = new URL(CALLBACK);
    back.searchParams.set("code", code);
    back.searchParams.set("state", attempt.state);
    response.writeHead(302, {
      Location: back.href,
      "Set-Cookie": `${COOKIE}=${key}; Path=/; HttpOnly; SameSite=Lax`,
    });
    response.end();
  };

  const token = (type: string, claims: object): string => {
    const content = `${encode({ alg: "EdDSA", typ: type, kid })}.${encode(claims)}`;
    return `${content}.${sign(null, Buffer.from(content), privateKey).toString("base64url")}`;
  };

  const handlers: Record<string, Handler> = {
    "GET /.well-known/openid-configuration": async (_request, response) => {
      sendJson(response, 200, {
        issuer: ISSUER,
        authorization_endpoint: `${ISSUER}/authorize`,
        token_endpoint: `${ISSUER}/token`,
        jwks_uri: `${ISSUER}/keys`,
        end_session_endpoint: `${ISSUER}/end-session`,
        response_types_supported: ["code"],
        grant_types_supported: ["authorization_code"],
        subject_types_supported: ["public"],
        id_token_signing_alg_values_supported: ["EdDSA"],
        code_challenge_methods_supported: ["S256"],
        token_endpoint_auth_methods_supported: ["client_secret_basic", "client_secret_post"],
        scopes_supported: ["openid", "profile", "email"],
        backchannel_logout_supported: true,
        backchannel_logout_session_supported: true,
      });
      return Promise.resolve();
    },

    "GET /keys": async (_request, response) => {
      const key = publicKey.export({ format: "jwk" });
      sendJson(response, 200, { keys: [{ ...key, kid, alg: "EdDSA", use: "sig" }] });
      return Promise.resolve();
    },

    // Like authentik, it asks nobody twice: whoever logged in here in this browser goes straight
    // back, unless Zettel wants a login that is newer than theirs. In place of a password form
    // there is one button for each person the provider knows.
    "GET /authorize": async (request, response, { searchParams: asked }) => {
      const [state, nonce, challenge] = ["state", "nonce", "code_challenge"].map((name) =>
        asked.get(name),
      );
      const ours = asked.get("client_id") === CLIENT_ID && asked.get("redirect_uri") === CALLBACK;
      const complete =
        asked.get("response_type") === "code" && asked.get("code_challenge_method") === "S256";
      if (!ours || !complete || state == null || nonce == null || challenge == null) {
        send(response, 400, "text/plain", "this is not a request from the Zettel under test");
        return Promise.resolve();
      }
      const key = sessionKey(request);
      const session = sessions.get(key);
      if (session !== undefined && !tooOld(session, asked.get("max_age"))) {
        sendBack(response, { state, nonce, challenge }, session, key);
        return Promise.resolve();
      }
      const attempt = random();
      attempts.set(attempt, { state, nonce, challenge });
      const buttons = everyone.map(
        (who) =>
          `<form action="/approve"><input type="hidden" name="attempt" value="${attempt}"><button name="who" value="${who}">${known[who].name}</button></form>`,
      );
      sendPage(response, "Sign in to the test provider", buttons.join(""));
      return Promise.resolve();
    },

    "GET /approve": async (_request, response, { searchParams: asked }) => {
      const id = asked.get("attempt") ?? "";
      const attempt = attempts.get(id);
      const who = readWho(asked.get("who"));
      attempts.delete(id);
      if (attempt === undefined || who === null) {
        send(response, 400, "text/plain", "this sign-in was answered already");
        return Promise.resolve();
      }
      // A new login, and with it a new session of the provider in this browser.
      const key = random();
      const session = { who, sid: random(), since: seconds() };
      sessions.set(key, session);
      sendBack(response, attempt, session, key);
      return Promise.resolve();
    },

    "POST /token": async (request, response) => {
      const form = await readForm(request);
      const code = form.get("code") ?? "";
      const grant = grants.get(code);
      // A code works once, whatever becomes of this request.
      grants.delete(code);
      const verifier = form.get("code_verifier") ?? "";
      const proven = createHash("sha256").update(verifier).digest("base64url") === grant?.challenge;
      const trusted =
        clientSecret(request, form) === CLIENT_SECRET && form.get("redirect_uri") === CALLBACK;
      if (grant === undefined || !proven || !trusted) {
        sendJson(response, 400, { error: "invalid_grant" });
        return;
      }
      const { who, sid, since } = grant.session;
      const { name, email, groups } = known[who];
      const now = seconds();
      const claims = {
        iss: ISSUER,
        sub: `test-${who}`,
        aud: CLIENT_ID,
        iat: now,
        exp: now + 300,
        auth_time: since,
        nonce: grant.nonce,
        sid,
        email,
        name,
        groups,
      };
      const answer = { token_type: "Bearer", expires_in: 300, access_token: random() };
      sendJson(response, 200, { ...answer, id_token: token("JWT", claims) });
    },

    "GET /end-session": async (request, response) => {
      sessions.delete(sessionKey(request));
      sendPage(response, "Signed out of the test provider", "");
      return Promise.resolve();
    },
  };

  const server = createServer((request, response) => {
    const url = new URL(request.url ?? "/", ISSUER);
    const handler = handlers[`${request.method ?? "GET"} ${url.pathname}`];
    if (handler === undefined) {
      send(response, 404, "text/plain", "the test provider has no such page");
      return;
    }
    handler(request, response, url).catch((error: unknown) => {
      send(response, 500, "text/plain", String(error));
    });
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(Number(new URL(ISSUER).port), "127.0.0.1", resolve);
  });

  return {
    async signOut(who) {
      // The provider forgets the person in every browser, and tells Zettel about each session.
      const ended = [...sessions].filter(([, session]) => session.who === who);
      let status = 204;
      for (const [key, { sid }] of ended) {
        sessions.delete(key);
        const now = seconds();
        const claims = {
          iss: ISSUER,
          aud: CLIENT_ID,
          iat: now,
          exp: now + 3600,
          jti: random(),
          sub: `test-${who}`,
          sid,
          events: { [LOGOUT_EVENT]: {} },
        };
        const body = new URLSearchParams({ logout_token: token("logout+jwt", claims) });
        // As authentik sends it: a form, from its server, with no `Origin`.
        const answer = await fetch(BACK_CHANNEL, { method: "POST", body });
        status = Math.max(status, answer.status);
      }
      return status;
    },
    stop: () =>
      new Promise((resolve) => {
        server.closeAllConnections();
        server.close(() => resolve());
      }),
  };
}

/** The address of the provider's sign-in page, where a browser on its way there is. */
export const atProvider = new RegExp(`^${ISSUER}/authorize`);

/**
 * Answers the provider's sign-in page as one of the people it knows. The page comes only when the
 * provider does not know anybody in this browser, or Zettel wants a newer login.
 */
export async function signInAtProvider(page: Page, who: Who): Promise<void> {
  await expect(page).toHaveURL(atProvider);
  await page.getByRole("button", { name: known[who].name, exact: true }).click();
}

/**
 * The pages of the provider that this page was shown from now on. A browser that is sent through
 * the provider and straight back, because it is known there, is never shown one.
 */
export function providerPagesShown(page: Page): string[] {
  const shown: string[] = [];
  page.on("framenavigated", (frame) => {
    if (frame === page.mainFrame() && frame.url().startsWith(ISSUER)) shown.push(frame.url());
  });
  return shown;
}

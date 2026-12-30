import { createHash } from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { text } from "node:stream/consumers";

import { expect, type Page } from "@playwright/test";

import { ORIGIN } from "./app.ts";
import {
  everyone,
  known,
  newState,
  random,
  readWho,
  seconds,
  type Attempt,
  type Session,
  type State,
  type Who,
} from "./provider-state.ts";

export { known, type Who } from "./provider-state.ts";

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

interface Asked {
  request: IncomingMessage;
  response: ServerResponse;
  /** The parameters in the address. */
  asked: URLSearchParams;
}

type Handler = (state: State, call: Asked) => Promise<void> | void;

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

/** Sends the browser back to Zettel with a code for this person, as after a login. */
function sendBack(state: State, response: ServerResponse, attempt: Attempt, key: string): void {
  const session = state.sessions.get(key);
  if (session === undefined) return;
  const code = random();
  state.grants.set(code, { ...attempt, session });
  const back = new URL(CALLBACK);
  back.searchParams.set("code", code);
  back.searchParams.set("state", attempt.state);
  response.writeHead(302, {
    Location: back.href,
    "Set-Cookie": `${COOKIE}=${key}; Path=/; HttpOnly; SameSite=Lax`,
  });
  response.end();
}

/** What Zettel asks with, if this is a request of the Zettel under test and a complete one. */
function readAttempt(asked: URLSearchParams): Attempt | null {
  const [state, nonce, challenge] = ["state", "nonce", "code_challenge"].map((name) =>
    asked.get(name),
  );
  const ours = asked.get("client_id") === CLIENT_ID && asked.get("redirect_uri") === CALLBACK;
  const complete =
    asked.get("response_type") === "code" && asked.get("code_challenge_method") === "S256";
  if (!ours || !complete || state == null || nonce == null || challenge == null) return null;
  return { state, nonce, challenge };
}

const discovery: Handler = (_state, { response }) => {
  sendJson(response, 200, {
    issuer: ISSUER,
    authorization_endpoint: `${ISSUER}/authorize`,
    token_endpoint: `${ISSUER}/token`,
    jwks_uri: `${ISSUER}/keys`,
    end_session_endpoint: `${ISSUER}/end-session`,
    response_types_supported: ["code"],
    grant_types_supported: ["authorization_code", "refresh_token"],
    subject_types_supported: ["public"],
    id_token_signing_alg_values_supported: ["EdDSA"],
    code_challenge_methods_supported: ["S256"],
    token_endpoint_auth_methods_supported: ["client_secret_basic", "client_secret_post"],
    scopes_supported: ["openid", "profile", "email", "offline_access"],
    backchannel_logout_supported: true,
    backchannel_logout_session_supported: true,
  });
};

/**
 * Like authentik, it asks nobody twice: whoever logged in here in this browser goes straight back,
 * unless Zettel wants a login that is newer than theirs. In place of a password form there is one
 * button for each person the provider knows.
 */
const authorize: Handler = (state, { request, response, asked }) => {
  const wanted = readAttempt(asked);
  if (wanted === null) {
    send(response, 400, "text/plain", "this is not a request from the Zettel under test");
    return;
  }
  const key = sessionKey(request);
  const session = state.sessions.get(key);
  if (session !== undefined && !tooOld(session, asked.get("max_age"))) {
    sendBack(state, response, wanted, key);
    return;
  }
  const attempt = random();
  state.attempts.set(attempt, wanted);
  const buttons = everyone.map(
    (who) =>
      `<form action="/approve"><input type="hidden" name="attempt" value="${attempt}"><button name="who" value="${who}">${known[who].name}</button></form>`,
  );
  sendPage(response, "Sign in to the test provider", buttons.join(""));
};

const approve: Handler = (state, { response, asked }) => {
  const id = asked.get("attempt") ?? "";
  const attempt = state.attempts.get(id);
  const who = readWho(asked.get("who"));
  state.attempts.delete(id);
  if (attempt === undefined || who === null || state.gone.has(who)) {
    send(response, 400, "text/plain", "this sign-in was answered already");
    return;
  }
  // A new login, and with it a new session of the provider in this browser.
  const key = random();
  state.sessions.set(key, { who, sid: random(), since: seconds() });
  sendBack(state, response, attempt, key);
};

/** What the provider says about somebody it lets in, and what to ask it with the next time. */
function answerAbout(state: State, session: Session, nonce: string | undefined): object {
  const { who, sid, since } = session;
  const { name, email } = known[who];
  const groups = state.groups.get(who) ?? known[who].groups;
  const now = seconds();
  const claims = {
    iss: ISSUER,
    sub: `test-${who}`,
    aud: CLIENT_ID,
    iat: now,
    exp: now + 300,
    auth_time: since,
    nonce,
    sid,
    email,
    name,
    groups,
  };
  const next = random();
  state.refreshes.set(next, session);
  return {
    token_type: "Bearer",
    expires_in: 300,
    access_token: random(),
    refresh_token: next,
    id_token: state.token("JWT", claims),
  };
}

/** Like authentik, it takes a token once, and says no more about somebody who was deactivated. */
function refresh(state: State, form: URLSearchParams): object | null {
  const token = form.get("refresh_token") ?? "";
  const session = state.refreshes.get(token);
  state.refreshes.delete(token);
  if (session === undefined || state.gone.has(session.who)) return null;
  return answerAbout(state, session, undefined);
}

const exchange: Handler = async (state, { request, response }) => {
  const form = await readForm(request);
  if (form.get("grant_type") === "refresh_token") {
    const answer = clientSecret(request, form) === CLIENT_SECRET ? refresh(state, form) : null;
    sendJson(response, answer === null ? 400 : 200, answer ?? { error: "invalid_grant" });
    return;
  }
  const code = form.get("code") ?? "";
  const grant = state.grants.get(code);
  // A code works once, whatever becomes of this request.
  state.grants.delete(code);
  const verifier = form.get("code_verifier") ?? "";
  const proven = createHash("sha256").update(verifier).digest("base64url") === grant?.challenge;
  const trusted =
    clientSecret(request, form) === CLIENT_SECRET && form.get("redirect_uri") === CALLBACK;
  if (grant === undefined || !proven || !trusted) {
    sendJson(response, 400, { error: "invalid_grant" });
    return;
  }
  sendJson(response, 200, answerAbout(state, grant.session, grant.nonce));
};

const handlers: Record<string, Handler> = {
  "GET /.well-known/openid-configuration": discovery,
  "GET /keys": ({ keys }, { response }) => {
    sendJson(response, 200, keys);
  },
  "GET /authorize": authorize,
  "GET /approve": approve,
  "POST /token": exchange,
  "GET /end-session": ({ sessions }, { request, response }) => {
    sessions.delete(sessionKey(request));
    sendPage(response, "Signed out of the test provider", "");
  },
};

/** Tells Zettel, server to server, that this session of the provider has ended. */
async function announceLogout(state: State, who: Who, sid: string): Promise<number> {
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
  const body = new URLSearchParams({ logout_token: state.token("logout+jwt", claims) });
  // As authentik sends it: a form, from its server, with no `Origin`.
  const answer = await fetch(BACK_CHANNEL, { method: "POST", body });
  return answer.status;
}

/** The provider forgets the person in every browser, and tells Zettel about each session. */
async function signOutEverywhere(state: State, who: Who): Promise<number> {
  const ended = [...state.sessions].filter(([, session]) => session.who === who);
  let status = 204;
  for (const [key, { sid }] of ended) {
    state.sessions.delete(key);
    status = Math.max(status, await announceLogout(state, who, sid));
  }
  return status;
}

export interface Provider {
  /**
   * What the provider does when somebody signs out there: it forgets them, and tells Zettel,
   * server to server. The answer is Zettel's status, the worst of them if there were several.
   */
  signOut(who: Who): Promise<number>;
  /** What an admin of the provider does when somebody leaves. It ends their sessions there, too. */
  deactivate(who: Who): Promise<number>;
  /** Puts somebody into these groups, and out of all others. */
  regroup(who: Who, groups: readonly string[]): void;
  /** They may log in again. */
  letIn(who: Who): void;
  stop(): Promise<void>;
}

/** Starts the provider. */
export async function startProvider(): Promise<Provider> {
  const state = newState();
  const server = createServer((request, response) => {
    const url = new URL(request.url ?? "/", ISSUER);
    const handler = handlers[`${request.method ?? "GET"} ${url.pathname}`];
    if (handler === undefined) {
      send(response, 404, "text/plain", "the test provider has no such page");
      return;
    }
    const call = { request, response, asked: url.searchParams };
    Promise.resolve(handler(state, call)).catch((error: unknown) => {
      send(response, 500, "text/plain", String(error));
    });
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(Number(new URL(ISSUER).port), "127.0.0.1", resolve);
  });
  return {
    signOut: (who) => signOutEverywhere(state, who),
    deactivate: (who) => {
      state.gone.add(who);
      return signOutEverywhere(state, who);
    },
    regroup: (who, groups) => {
      state.groups.set(who, groups);
    },
    letIn: (who) => {
      state.gone.delete(who);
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

/**
 * A sign-in provider (OpenID Connect) that lets nobody in without a passkey, and knows one person. It runs in
 * the test's own process, where the server under test takes plain `http` from a provider.
 *
 * The passkey is a real one as far as the provider can tell: the browser signs a challenge with a key that
 * only it has, after it made sure of the person, and the provider checks all of that. What is made up is the
 * device that keeps the key (`givePasskey`).
 */
import {
  createHash,
  generateKeyPairSync,
  randomBytes,
  sign,
  verify,
  type KeyObject,
} from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { text } from "node:stream/consumers";

import type { Page } from "@playwright/test";

/** What the server under test is told about the provider (`scripts/ci/desktop-server.sh`). */
export interface Registration {
  readonly issuer: string;
  readonly clientId: string;
  readonly clientSecret: string;
  /** The address of the server, to which the browser comes back. */
  readonly server: string;
}

/** Whom the provider knows. */
export const PERSON = { subject: "passkey-ana", name: "Ana", email: "ana@sso.example.org" };

const random = (): string => randomBytes(32).toString("base64url");
const seconds = (): number => Math.floor(Date.now() / 1000);
const sha256 = (data: string | Buffer): Buffer => createHash("sha256").update(data).digest();
const encoded = (value: object): string => Buffer.from(JSON.stringify(value)).toString("base64url");

/** What Zettel asks for, from the first request to the code. */
interface Attempt {
  readonly state: string;
  readonly nonce: string;
  readonly pkce: string;
}

/** The script of the sign-in page: the one thing it can do is to ask the browser for a passkey. */
const ASK = `
const bytes = (text) => Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), (one) => one.charCodeAt(0));
const written = (buffer) => btoa(String.fromCharCode(...new Uint8Array(buffer)));
const said = document.querySelector("output");
document.querySelector("button").addEventListener("click", async () => {
  try {
    const { challenge } = document.body.dataset;
    const { response } = await navigator.credentials.get({
      publicKey: { challenge: bytes(challenge), rpId: location.hostname, userVerification: "required", timeout: 5000 },
    });
    const form = document.querySelector("form");
    for (const name of ["authenticatorData", "clientDataJSON", "signature"]) form.elements[name].value = written(response[name]);
    form.submit();
  } catch (error) {
    said.textContent = "No passkey: " + error.name;
  }
});`;

const PAGE = (attempt: string, challenge: string): string => `<!doctype html><html lang="en">
<title>Sign in to the test provider</title>
<body data-challenge="${challenge}"><h1>Sign in to the test provider</h1>
<button>Sign in with a passkey</button><output></output>
<form method="post" action="/passkey"><input type="hidden" name="attempt" value="${attempt}">
<input type="hidden" name="authenticatorData"><input type="hidden" name="clientDataJSON">
<input type="hidden" name="signature"></form><script>${ASK}</script></body></html>`;

/** The bit of what a device says about itself that means: it made sure of the person. */
const USER_VERIFIED = 0x04;

export class PasskeyProvider {
  readonly #who: Registration;
  readonly #signing = generateKeyPairSync("ed25519");
  readonly #passkey = generateKeyPairSync("ec", { namedCurve: "P-256" });
  readonly #attempts = new Map<string, Attempt & { readonly challenge: string }>();
  readonly #grants = new Map<string, Attempt & { readonly since: number }>();
  readonly #server = createServer((request, response) => {
    this.#answer(request, response).catch((error: unknown) => {
      response.writeHead(500).end(String(error));
    });
  });

  constructor(who: Registration) {
    this.#who = who;
  }

  async start(): Promise<void> {
    await new Promise<void>((resolve, reject) => {
      this.#server.once("error", reject);
      this.#server.listen(Number(new URL(this.#who.issuer).port), "127.0.0.1", resolve);
    });
  }

  async stop(): Promise<void> {
    this.#server.closeAllConnections();
    await new Promise((resolve) => this.#server.close(resolve));
  }

  /** Puts the person's passkey into a device of this browser, which makes sure of the person by itself. */
  async givePasskey(page: Page): Promise<void> {
    const devices = await page.context().newCDPSession(page);
    await devices.send("WebAuthn.enable");
    const { authenticatorId } = await devices.send("WebAuthn.addVirtualAuthenticator", {
      options: {
        protocol: "ctap2",
        transport: "internal",
        hasResidentKey: true,
        hasUserVerification: true,
        isUserVerified: true,
        automaticPresenceSimulation: true,
      },
    });
    const key = this.#passkey.privateKey.export({ format: "der", type: "pkcs8" });
    await devices.send("WebAuthn.addCredential", {
      authenticatorId,
      credential: {
        credentialId: randomBytes(16).toString("base64"),
        isResidentCredential: true,
        rpId: new URL(this.#who.issuer).hostname,
        privateKey: key.toString("base64"),
        userHandle: Buffer.from(PERSON.subject).toString("base64"),
        signCount: 0,
      },
    });
  }

  async #answer(request: IncomingMessage, response: ServerResponse): Promise<void> {
    const { issuer } = this.#who;
    const { pathname, searchParams } = new URL(request.url ?? "/", issuer);
    const json = (value: object, status = 200): void => {
      response.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(value));
    };
    switch (`${request.method ?? ""} ${pathname}`) {
      case "GET /.well-known/openid-configuration":
        json({
          issuer,
          authorization_endpoint: `${issuer}/authorize`,
          token_endpoint: `${issuer}/token`,
          jwks_uri: `${issuer}/keys`,
          response_types_supported: ["code"],
          subject_types_supported: ["public"],
          id_token_signing_alg_values_supported: ["EdDSA"],
          code_challenge_methods_supported: ["S256"],
          token_endpoint_auth_methods_supported: ["client_secret_basic", "client_secret_post"],
        });
        return;
      case "GET /keys": {
        const key = this.#signing.publicKey.export({ format: "jwk" });
        json({ keys: [{ ...key, kid: "one", alg: "EdDSA", use: "sig" }] });
        return;
      }
      case "GET /authorize":
        this.#ask(searchParams, response);
        return;
      case "POST /passkey":
        this.#letIn(new URLSearchParams(await text(request)), response);
        return;
      case "POST /token": {
        const token = this.#redeem(request, new URLSearchParams(await text(request)));
        if (token === null) json({ error: "invalid_grant" }, 400);
        else
          json({ token_type: "Bearer", expires_in: 300, access_token: random(), id_token: token });
        return;
      }
      default:
        response.writeHead(404).end();
    }
  }

  /** It remembers nobody: each time there is the page with the one button. */
  #ask(asked: URLSearchParams, response: ServerResponse): void {
    const [state, nonce, pkce] = ["state", "nonce", "code_challenge"].map((name) =>
      asked.get(name),
    );
    if (state == null || nonce == null || pkce == null) {
      response.writeHead(400).end();
      return;
    }
    const [attempt, challenge] = [random(), random()];
    this.#attempts.set(attempt, { state, nonce, pkce, challenge });
    response
      .writeHead(200, { "content-type": "text/html; charset=utf-8" })
      .end(PAGE(attempt, challenge));
  }

  #letIn(form: URLSearchParams, response: ServerResponse): void {
    const id = form.get("attempt") ?? "";
    const attempt = this.#attempts.get(id);
    this.#attempts.delete(id);
    if (attempt === undefined || !this.#proves(form, attempt.challenge)) {
      response.writeHead(403).end("no passkey of anybody here");
      return;
    }
    const code = random();
    this.#grants.set(code, { ...attempt, since: seconds() });
    const back = new URL("/api/auth/sso/oidc/callback", this.#who.server);
    back.search = new URLSearchParams({ code, state: attempt.state }).toString();
    response.writeHead(303, { location: back.href }).end();
  }

  /** Whether this is the passkey's own signature, made here and for this challenge, for a person it knows. */
  #proves(form: URLSearchParams, challenge: string): boolean {
    const [device, client, signature] = ["authenticatorData", "clientDataJSON", "signature"].map(
      (name) => Buffer.from(form.get(name) ?? "", "base64"),
    );
    if (device === undefined || client === undefined || signature === undefined) return false;
    const { origin, hostname } = new URL(this.#who.issuer);
    const said = client.toString("utf8");
    const signed = Buffer.concat([device, sha256(client)]);
    const key: KeyObject = this.#passkey.publicKey;
    return (
      said.includes(`"challenge":"${challenge}"`) &&
      said.includes(`"origin":"${origin}"`) &&
      device.subarray(0, 32).equals(sha256(hostname)) &&
      ((device[32] ?? 0) & USER_VERIFIED) !== 0 &&
      verify("sha256", signed, key, signature)
    );
  }

  #redeem(request: IncomingMessage, form: URLSearchParams): string | null {
    const code = form.get("code") ?? "";
    const grant = this.#grants.get(code);
    this.#grants.delete(code);
    const { issuer, clientId, clientSecret } = this.#who;
    const basic = Buffer.from(`${clientId}:${clientSecret}`).toString("base64");
    const isKnown =
      request.headers.authorization === `Basic ${basic}` ||
      form.get("client_secret") === clientSecret;
    const proven = sha256(form.get("code_verifier") ?? "").toString("base64url");
    if (grant === undefined || !isKnown || proven !== grant.pkce) return null;
    const { subject: sub, name, email } = PERSON;
    const now = seconds();
    const times = { iat: now, exp: now + 300, auth_time: grant.since };
    const about = { iss: issuer, aud: clientId, nonce: grant.nonce, sid: random(), ...times };
    const head = { alg: "EdDSA", typ: "JWT", kid: "one" };
    const content = `${encoded(head)}.${encoded({ ...about, sub, name, email })}`;
    const signature = sign(null, Buffer.from(content), this.#signing.privateKey);
    return `${content}.${signature.toString("base64url")}`;
  }
}

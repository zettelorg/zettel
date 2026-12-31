import { createHash, randomBytes } from "node:crypto";
import { createServer } from "node:http";

import { expect, request, test, type APIRequestContext, type Page } from "@playwright/test";

import type { ClaimAppSession } from "../src/api/types.ts";
import { claim, newPerson, ORIGIN, type Plain, read, whoAmI } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import {
  known,
  NAME,
  providerPagesShown,
  signInAtProvider,
  startProvider,
  type Provider,
} from "./support/provider.ts";

/**
 * Signing in to the desktop app through the browser of the system: this is that browser, on the
 * real server. The app itself is a stand-in, which does what `desktop/src/main/sign-in/` does. How
 * the app does it is tested in `desktop/`.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

/** What the stand-in answers the browser with. Zettel says it nowhere, so whoever sees it is at the app. */
const APP_SAYS = "This is the stand-in for the desktop app.";

let provider: Provider | null = null;

test.beforeAll(async () => {
  provider = await startProvider();
});
test.afterAll(async () => {
  await provider?.stop();
});

/** What the app has: its secret, where it listens, and cookies of its own. */
interface TheApp {
  /** The address that it opens in the browser. */
  readonly address: string;
  /** What the browser brought, once it has. */
  readonly told: Promise<URLSearchParams>;
  /** Gives the server what it was told, as the app does from the session of its window. */
  claim(code: string): Promise<unknown>;
  readonly window: APIRequestContext;
  close(): Promise<void>;
}

async function startApp(purpose: "sign_in" | "again" = "sign_in"): Promise<TheApp> {
  const [verifier, state] = [randomBytes(32).toString("hex"), randomBytes(32).toString("hex")];
  const challenge = createHash("sha256").update(verifier).digest("hex");
  let tell: (told: URLSearchParams) => void = () => undefined;
  const told = new Promise<URLSearchParams>((resolve) => {
    tell = resolve;
  });
  const server = createServer((asked, response) => {
    const { searchParams } = new URL(asked.url ?? "/", "http://127.0.0.1");
    response.writeHead(200, { "content-type": "text/plain" }).end(APP_SAYS);
    if (searchParams.get("state") === state) tell(searchParams);
  });
  await new Promise<void>((resolve) => {
    server.listen(0, "127.0.0.1", resolve);
  });
  const listens = server.address();
  if (listens === null || typeof listens === "string") throw new Error("the app has no port");
  const port = String(listens.port);
  const search = new URLSearchParams({ provider: "oidc", purpose, challenge, state, port });
  const window = await request.newContext({
    baseURL: ORIGIN,
    extraHTTPHeaders: { origin: ORIGIN },
  });
  return {
    address: `/app-sign-in?${search.toString()}`,
    told,
    claim: async (code) => {
      const answer = await window.post("/api/auth/app/session", {
        data: { purpose, code, verifier } satisfies Plain<ClaimAppSession>,
      });
      const end: unknown = await answer.json();
      return end;
    },
    window,
    close: async () => {
      await window.dispose();
      server.closeAllConnections();
      await new Promise((resolve) => {
        server.close(resolve);
      });
    },
  };
}

const main = (page: Page) => page.getByRole("main");
const theApp = "Zettel app on this computer";

/** The cookies of the browser, but for what the provider keeps there. */
async function cookiesOf(page: Page): Promise<string[]> {
  const all = await page.context().cookies(ORIGIN);
  return all.map(({ name, value }) => `${name}=${value}`).filter((it) => it.startsWith("zettel"));
}

test("Cy signs in to the app in Ana's browser, whose own session stays as it is", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await expect(page).toHaveURL(/\/w\/family$/);
  const [before, cookies] = [await whoAmI(page), await cookiesOf(page)];

  const app = await startApp();
  await page.goto(app.address);
  await signInAtProvider(page, "cy");
  await expect(page).toHaveURL(/\/app-sign-in\/question$/);
  await expect(main(page)).toContainText(`Sign in to the ${theApp} as ${known.cy.email}?`);
  await expectAccessibleAtEverySize(page);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();

  // The page of the app is what the browser shows now, on this computer.
  await expect(page).toHaveURL(/^http:\/\/127\.0\.0\.1:\d+\//);
  await expect(page.getByText(APP_SAYS)).toBeVisible();
  const code = (await app.told).get("code") ?? "";
  expect(await app.claim(code)).toEqual({ end: "signed_in" });
  const session: unknown = await (await app.window.get("/api/session")).json();
  expect(read(session, "me", "email")).toBe(known.cy.email);
  // The code was worth one try.
  expect(await app.claim(code)).toEqual({ end: "refused", why: "expired" });

  expect(await cookiesOf(page)).toEqual(cookies);
  await page.goto("/");
  await expect(page).toHaveURL(/\/w\/family$/);
  expect(await whoAmI(page)).toEqual(before);
  await app.close();
});

test("somebody whom the provider knows is asked all the same, and a no tells the app", async ({
  browser,
}) => {
  const page = await newPerson(browser);
  const first = await startApp();
  await page.goto(first.address);
  await signInAtProvider(page, "sam");
  await expect(main(page)).toContainText(theApp);
  await first.close();

  // The provider asks nothing this time, and Zettel still does.
  const app = await startApp();
  const shown = providerPagesShown(page);
  await page.goto(app.address);
  await expect(main(page)).toContainText(`${theApp} as ${known.sam.email}?`);
  expect(shown).toEqual([]);
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByText(APP_SAYS)).toBeVisible();
  const told = await app.told;
  expect([told.get("error"), told.get("code")]).toEqual(["cancelled", null]);

  // The question is over for whoever goes back to it.
  await page.goto("/app-sign-in/question");
  await expect(
    page.getByRole("heading", { level: 1, name: "This question is no longer open" }),
  ).toBeVisible();
  await expectAccessibleAtEverySize(page);
  expect(await cookiesOf(page)).toEqual([]);
  await app.close();
  await page.context().close();
});

/** An app of before lets its page go to the address that a newer one stops, and shows it in its window. */
test("in the window of an older app the same address signs in as before", async ({ browser }) => {
  const page = await newPerson(browser);
  await page.goto("/app-sign-in?provider=oidc&purpose=sign_in&next=%2Faccount%2Fsecurity");
  await signInAtProvider(page, "cy");
  await expect(page).toHaveURL(/\/account\/security$/);
  await expect(page.getByRole("region", { name: "Sign-in methods" })).toContainText(NAME);
  await page.context().close();
});

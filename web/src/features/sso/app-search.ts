import { parseText } from "@/api/boundary";
import type { AppSignIn, AppSignInPurpose, ProviderKey, StartSso } from "@/api/types";

import { returnPath } from "./return-path";

/** What each of them is for whoever signs in in the window that shows the page. */
const inWindow = {
  sign_in: (next) => ({ purpose: "sign_in", return_to: next }),
  again: (next) => ({ purpose: "again", return_to: next }),
  link: () => ({ purpose: "link" }),
} as const satisfies Record<AppSignInPurpose, (next: string) => StartSso>;

const purposes = ["sign_in", "again", "link"] as const satisfies readonly AppSignInPurpose[];

/** What the address of `/app-sign-in` asks for, whoever wrote it. */
export interface AppSearch {
  provider: ProviderKey;
  /** What to start: for the desktop app that opened this browser, or in this very window. */
  start: StartSso;
}

/** What the desktop app adds for the browser. */
const added = ["challenge", "state", "port"] as const;

function readApp(purpose: AppSignInPurpose, search: URLSearchParams): AppSignIn | null {
  const [challenge, state, port] = added.map((name) => search.get(name) ?? undefined);
  const app = {
    purpose,
    challenge: parseText("AppSignInChallenge", challenge),
    state: parseText("AppSignInState", state),
    port: Number(port),
  };
  if (app.challenge === null || app.state === null || !Number.isInteger(app.port)) return null;
  return { ...app, challenge: app.challenge, state: app.state };
}

/**
 * Reads the part of an address after the path. `null`: it does not say what to do.
 *
 * With what an app has added, this is the browser of the system, on its way for that app. Without
 * any of that, it is the window of an app that let its page go here (`goOnInBrowser`), because it
 * does not know this address: the sign-in happens in the window then, as before there was this one.
 */
export function readAppSearch(text: string): AppSearch | null {
  const search = new URLSearchParams(text);
  const provider = search.get("provider");
  const purpose = purposes.find((word) => word === search.get("purpose"));
  if (provider === null || purpose === undefined) return null;
  if (!added.some((name) => search.has(name))) {
    return { provider, start: inWindow[purpose](returnPath(search.get("next") ?? "/")) };
  }
  const app = readApp(purpose, search);
  return app === null ? null : { provider, start: { purpose: "app", app } };
}

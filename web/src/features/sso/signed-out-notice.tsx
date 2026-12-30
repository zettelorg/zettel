import { useState } from "react";

import type { SsoProvider } from "@/api/types";
import { desktopApp } from "@/lib/desktop";
import { signedOutHere } from "@/lib/signed-out";
import { Callout } from "@/ui";
import { textLink } from "@/lib/auth-page";

import { ProviderAddress } from "./provider-address";
import { useSignInMethods } from "./use-sign-in-methods";

/** The provider's page for ending its session, if it has one that a browser may be sent to. */
function signOutPage({ sign_out_url: address }: SsoProvider): string | null {
  return address === null ? null : (ProviderAddress.read(address)?.href ?? null);
}

/** The browser that the provider knows somebody in: from the desktop app it is that of the system. */
const whichBrowser = () =>
  desktopApp() === null
    ? { knows: "This browser", where: "in this browser, and it" }
    : {
        knows: "The browser of this computer",
        where: "in this app, and the browser of this computer",
      };

/**
 * For the sign-in page of somebody who has just signed out. Signing out of Zettel leaves the
 * provider's own session alone, and while that lasts its button signs in whoever presses it as the
 * person before, with no password asked. On a computer that others use that is the next person,
 * so the page says it in so many words, and offers the provider's sign-out page where it has one
 * that a browser may be sent to. Nothing is shown on a server without a provider.
 */
export function SignedOutNotice() {
  const { data } = useSignInMethods();
  return (data?.providers ?? []).map((provider) => {
    const page = signOutPage(provider);
    const { key, name } = provider;
    return (
      <Callout key={key} tone="warn">
        <p className="text-pretty">
          {whichBrowser().knows} may still be signed in to {name}. Until it is signed out there too,
          whoever presses its button here next is signed in as you, without a password.{" "}
          {page === null ? (
            `Sign out on ${name}'s own page as well.`
          ) : (
            <a href={page} rel="noreferrer" className={textLink}>
              Sign out of {name} too
            </a>
          )}
        </p>
      </Callout>
    );
  });
}

/** What a provider's button does to whoever is known there: its verb, and what comes of it. */
const outcomes = {
  Continue: "sign in",
  Join: "join",
} as const;

export interface LastUserWarningProps {
  providers: readonly SsoProvider[];
  /** The verb on the buttons this stands above. */
  verb: keyof typeof outcomes;
  /** What else pressing the button costs, as the end of a sentence: ", and use up this invite". */
  cost?: string;
}

/**
 * For whoever comes to a browser that somebody signed out of: the other side of
 * `SignedOutNotice`. While the provider still knows the person before, its button acts as them.
 * On a shared computer that is how one person joins by another's invite, or opens another's
 * notes, without anybody typing a password. It shows until somebody signs in here again.
 *
 * Not for joining in the desktop app. That stays in the window of the app, which has forgotten the
 * cookies of the provider with the sign-out, and the browser of the computer has no part in it.
 */
export function LastUserWarning({ providers, verb, cost = "" }: LastUserWarningProps) {
  // Read when the buttons are first drawn: a sign-out in another tab reloads this one anyway.
  const [signedOut] = useState(signedOutHere);
  if (!signedOut || (verb === "Join" && desktopApp() !== null)) return null;
  return providers.map((provider) => {
    const page = signOutPage(provider);
    const { key, name } = provider;
    return (
      <Callout key={key} tone="warn">
        <p className="text-pretty">
          Somebody signed out of Zettel {whichBrowser().where} may still be signed in to {name}. “
          {verb} with {name}” would then {outcomes[verb]} as whoever used {name} here last{cost}. If
          that was not you,{" "}
          {page === null ? (
            `sign out on ${name}’s own page first.`
          ) : (
            <>
              <a href={page} rel="noreferrer" className={textLink}>
                sign out of {name}
              </a>{" "}
              first.
            </>
          )}
        </p>
      </Callout>
    );
  });
}

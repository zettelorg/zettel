import type { QueryClient } from "@tanstack/react-query";

import { signInMethodsQuery } from "@/api/sign-in-methods";
import type { ProviderName, SsoFailure } from "@/api/types";
import { Callout, showToast, type CalloutTone, type ToastTone } from "@/ui";

import { inviteOver } from "./use-sign-in-methods";

/**
 * How a failed sign-in is told: how serious it looks, and one or two sentences. No sentence begins
 * with the provider's name, which is written as its admin wrote it, often in lower case.
 */
export interface FailureWords {
  /** `neutral`: try again. `warn`: somebody has to do something first. `danger`: something is broken. */
  tone: CalloutTone;
  /** What happened, then what to do next, and whether an admin is needed for it. */
  say: (provider: ProviderName) => string;
  /**
   * Where the way on is: `password` when it is the password form of the sign-in page, which is
   * then shown also where it is left out. `other_address`: an invite, or the password of an account
   * with another email address. `provider`: its button, whatever came before. `elsewhere`:
   * another try, an admin.
   */
  next: "password" | "other_address" | "provider" | "elsewhere";
}

/** One entry for each reason the server gives. `tsc` fails here when it learns a new one. */
const sentences = {
  setup_required: {
    tone: "warn",
    next: "elsewhere",
    say: () =>
      "This server is not set up yet. Open the setup link that it printed when it started, or ask whoever runs it.",
  },
  cancelled: {
    tone: "neutral",
    next: "elsewhere",
    say: (provider) =>
      `You came back from ${provider} before it was done, so nothing changed. Try again when you are ready.`,
  },
  expired: {
    tone: "neutral",
    next: "elsewhere",
    say: () =>
      "That attempt is over: it took longer than ten minutes, or it began in another browser. Start again from here.",
  },
  not_fresh: {
    tone: "warn",
    next: "elsewhere",
    say: (provider) =>
      `This step needs proof that it is you, and ${provider} did not ask you to sign in again. Try again, and sign out of ${provider} first if it happens twice.`,
  },
  provider_unavailable: {
    tone: "danger",
    next: "elsewhere",
    say: (provider) =>
      `Right now ${provider} does not answer. Try again in a moment, and tell an admin of this server if it stays that way.`,
  },
  provider_refused: {
    tone: "danger",
    next: "elsewhere",
    say: (provider) =>
      `The answer from ${provider} is one this server cannot accept. Trying again will not help: tell an admin of this server.`,
  },
  no_account: {
    tone: "warn",
    next: "other_address",
    say: (provider) =>
      `You are known to ${provider}, but you have no account here yet. Ask someone in a workspace for an invite link, and open it to join.`,
  },
  email_missing: {
    tone: "warn",
    next: "elsewhere",
    say: (provider) =>
      `An account here needs an email address, and ${provider} did not pass one on. Ask whoever manages ${provider} to add one to your profile there.`,
  },
  email_taken: {
    tone: "warn",
    next: "password",
    say: (provider) =>
      `An account with your email address exists here, and it is not connected to ${provider}. Type your password below: once it is checked, you can connect ${provider}.`,
  },
  account_disabled: {
    tone: "warn",
    next: "elsewhere",
    // The provider's list can have somebody as gone who has no account here, or one that is open.
    say: (provider) =>
      `Your account on this server is disabled, or ${provider} says that you are not active there. Ask an admin of this server.`,
  },
  already_linked: {
    tone: "warn",
    next: "provider",
    say: (provider) =>
      `That ${provider} account is connected already, to this account or to another one here, so nothing changed. Sign in through ${provider} to see which account it opens, or ask an admin of this server.`,
  },
  invite_invalid: { tone: "warn", next: "elsewhere", say: () => inviteOver },
  server_trouble: {
    tone: "danger",
    next: "elsewhere",
    say: () =>
      "Something went wrong on this server, and nothing was changed. Try again, and tell an admin of this server if it happens twice.",
  },
} as const satisfies Record<SsoFailure, FailureWords>;

/** For a word this build does not know: a newer server's, or whatever somebody wrote into a link. */
const unknown: FailureWords = {
  tone: "danger",
  next: "elsewhere",
  say: (provider) =>
    `Signing in through ${provider} did not work, and this page cannot say why. Try again, and tell an admin of this server if it happens twice.`,
};

const byWord = new Map<string, FailureWords>(Object.entries(sentences));

/**
 * The words for what the address says after `sso=`. The address is in anybody's hands, so its
 * text only ever chooses among these sentences and is never shown itself.
 */
export function failureWords(word: string): FailureWords {
  return byWord.get(word) ?? unknown;
}

export interface FailureNoticeProps {
  words: FailureWords | null;
  provider: ProviderName;
}

/** Why the last attempt through a provider ended without a sign-in. Nothing while none failed. */
export function FailureNotice({ words, provider }: FailureNoticeProps) {
  if (words === null) return null;
  return (
    <div role="alert">
      <Callout tone={words.tone}>{words.say(provider)}</Callout>
    </div>
  );
}

/** A toast has no tone for "somebody has to do something first", and says it as a failure. */
const toastTones = {
  neutral: "neutral",
  ok: "success",
  warn: "danger",
  danger: "danger",
} as const satisfies Record<CalloutTone, ToastTone>;

/** What the provider is called, from what the page asked the server before any screen. */
async function providerName(client: QueryClient): Promise<ProviderName> {
  try {
    const { providers } = await client.query(signInMethodsQuery);
    return providers[0]?.name ?? "the sign-in provider";
  } catch {
    // The sentence is worth saying without the name.
    return "the sign-in provider";
  }
}

/**
 * Tells somebody who is still signed in why signing in again failed. The server sends every
 * failure to the sign-in page, which sends whoever is signed in on to the app, so the page itself
 * never gets to say it. `word` is what the address had after `sso=`, and `client` the app's
 * cache, which no screen is there to reach it through. The message stays until it is dismissed:
 * it answers something the person just did, on a page they did not expect.
 */
export async function announceFailure(word: string, client: QueryClient): Promise<void> {
  const { tone, say } = failureWords(word);
  const description = say(await providerName(client));
  showToast({
    title: "Signing in again did not work",
    description,
    tone: toastTones[tone],
    timeout: 0,
  });
}

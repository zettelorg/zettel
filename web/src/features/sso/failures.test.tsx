import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { SsoFailure } from "@/api/types";

import { readAddress } from "./address";
import { FailureNotice, failureWords } from "./failures";

/** Every word the server can put in the address, with something its sentence has to say. */
const expected = {
  setup_required: /not set up yet\. Open the setup link/,
  cancelled: /came back from authentik before it was done.*Try again when you are ready/,
  expired: /longer than ten minutes.*Start again/,
  not_fresh:
    /proof that it is you, and authentik did not ask you to sign in again.*sign out of authentik first/,
  provider_unavailable:
    /authentik does not answer\. Try again in a moment.*tell an admin of this server/,
  provider_refused: /cannot accept\. Trying again will not help: tell an admin of this server/,
  no_account: /no account here yet\. Ask someone in a workspace for an invite link/,
  email_missing:
    /needs an email address, and authentik did not pass one on.*Ask whoever manages authentik/,
  email_taken: /not connected to authentik\. Type your password below/,
  account_disabled: /is disabled, or authentik says that you are not active there\. Ask an admin/,
  already_linked:
    /connected already, to this account or to another one here.*ask an admin of this server/,
  invite_invalid: /invite no longer works.*Ask for a new one/,
  server_trouble: /went wrong on this server.*Try again.*tell an admin of this server/,
} as const satisfies Record<SsoFailure, RegExp>;

describe("a sign-in through the provider that failed", () => {
  it.each(Object.entries(expected))("says what happened and what to do after %s", (word, text) => {
    const words = readAddress(`?sso=${word}`).failure;
    render(<FailureNotice words={words} provider="authentik" />);
    const notice = screen.getByRole("alert");
    expect(notice).toHaveTextContent(text);
    // One or two sentences, and nothing of the address itself.
    expect(notice.textContent.length).toBeLessThan(240);
    expect(notice).not.toHaveTextContent(word);
  });

  it("has a sentence of its own for each word", () => {
    const sentences = Object.keys(expected).map((word) => failureWords(word).say("authentik"));
    expect(new Set(sentences).size).toBe(sentences.length);
  });

  it("gives a general sentence for a word it does not know, and never prints the word", () => {
    const word = "<img src=x onerror=alert(1)>";
    const words = readAddress(`?sso=${encodeURIComponent(word)}`).failure;
    const { container } = render(<FailureNotice words={words} provider="authentik" />);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Signing in through authentik did not work, and this page cannot say why. Try again, and tell an admin of this server if it happens twice.",
    );
    expect(container.querySelector("img")).toBeNull();
    expect(container.innerHTML).not.toContain("onerror");
    expect(container).not.toHaveTextContent("img");
  });

  it("shows nothing when nothing failed", () => {
    const { container } = render(<FailureNotice words={null} provider="authentik" />);
    expect(container).toBeEmptyDOMElement();
  });
});

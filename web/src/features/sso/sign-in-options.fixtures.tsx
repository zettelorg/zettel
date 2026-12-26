import { screen } from "@testing-library/react";

import { SignInOptions, type SignInOptionsProps } from "./sign-in-options";

/** What the tests of the ways to sign in share: a stand-in for the password form, and where to look. */

const form = (
  <form aria-label="Password sign-in">
    <input aria-label="Email address" />
    <button type="submit">Sign in</button>
  </form>
);

/** The ways to sign in on the sign-in page, or wherever `changes` put them. */
export function options(changes: Partial<SignInOptionsProps> = {}) {
  return <SignInOptions place="page" proof="any" returnTo="/" passwordForm={form} {...changes} />;
}

export const METHODS = "GET /api/auth/methods";
export const START = "POST /api/auth/sso/{provider}/start";

export const passwordForm = () => screen.queryByRole("form", { name: "Password sign-in" });
export const typed = () => screen.getByRole("textbox", { name: "Email address" });
export const providerButton = () =>
  screen.findByRole("button", { name: "Continue with authentik" });

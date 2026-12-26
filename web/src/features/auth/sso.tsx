import type { ReactNode } from "react";

import type { InviteToken } from "@/api/types";

/**
 * Where single sign-on shows on these screens. No provider can be configured yet, so each place
 * shows the password form alone, as it does later on a server without a provider.
 */

export interface SignInOptionsProps {
  /** The sign-in page, or the dialog above a page whose session has ended. */
  place: "page" | "dialog";
  /** `fresh`: the person has to prove who they are now, although they may still be signed in. */
  proof: SignInProof;
  /** Where a provider sends the person back to. */
  returnTo: string;
  passwordForm: ReactNode;
}

export type SignInProof = "any" | "fresh";

/** The ways to sign in: a provider's button and what its last attempt failed with, then the form. */
export function SignInOptions({ passwordForm }: SignInOptionsProps) {
  return passwordForm;
}

export interface InviteSignInProps {
  token: InviteToken;
  passwordForm: ReactNode;
}

/** The ways to join for someone who opened an invite without being signed in. */
export function InviteSignIn({ passwordForm }: InviteSignInProps) {
  return passwordForm;
}

/** For someone who signed out here and may still be signed in at the provider. */
export function SignedOutNotice() {
  return null;
}

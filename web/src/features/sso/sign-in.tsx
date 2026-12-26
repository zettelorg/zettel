import type { ReactNode } from "react";

import type { InviteToken } from "@/api/types";

export interface SignInOptionsProps {
  /** The dialog never goes to the provider by itself. */
  place: "page" | "dialog";
  /** `fresh` after `reauthenticate`: the provider has to ask who it is. */
  proof: "any" | "fresh";
  /** Where to go afterwards, a path in this app. */
  returnTo: string;
  passwordForm: ReactNode;
}

/** The ways to sign in, and which of them is folded away. So far there is only the password. */
export function SignInOptions({ passwordForm }: SignInOptionsProps) {
  return passwordForm;
}

export interface InviteSignInProps {
  token: InviteToken;
  passwordForm: ReactNode;
}

/** The ways for somebody new to accept an invite. So far there is only the password. */
export function InviteSignIn({ passwordForm }: InviteSignInProps) {
  return passwordForm;
}

/** After signing out: how to end the session at the provider as well. Shows nothing yet. */
export function SignedOutNotice() {
  return null;
}

/** The ways into one's own account, for the security page. Shows nothing yet. */
export function SignInMethodsPanel() {
  return null;
}

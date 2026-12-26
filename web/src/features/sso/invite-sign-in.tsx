import type { ReactNode } from "react";

import type { InviteToken, PasswordSignIn } from "@/api/types";
import { FormError } from "@/ui";

import { AskAgain, Asking, FormPlace, Or, ProviderButtons } from "./parts";
import { LastUserWarning } from "./signed-out-notice";
import { useStanding, type Standing } from "./standing";
import { useReveal } from "./use-reveal";
import { useStartSso } from "./use-sign-in-methods";

export interface InviteSignInProps {
  token: InviteToken;
  passwordForm: ReactNode;
}

/**
 * Whether a new account with a password is offered next to a provider. Where passwords are for
 * admins such an account could never sign in.
 */
const formBeside = {
  everyone: true,
  admins: false,
} as const satisfies Record<PasswordSignIn, boolean>;

/**
 * Whether the page puts the form for a new account on the screen. It does not wait for the
 * server for long, and a server that cannot say what it offers may still take the account.
 */
function wantsForm(standing: Standing, slow: boolean): boolean {
  switch (standing.state) {
    case "asking":
      return slow;
    case "failed":
    case "plain":
      return true;
    case "offered":
      return formBeside[standing.methods.password];
  }
}

interface JoinProps {
  token: InviteToken;
  standing: Extract<Standing, { state: "offered" }>;
  /** The form for a new account is on the screen as well. */
  formShown: boolean;
}

/** Joining through a provider, above the form for a new account with a password. */
function Join({ token, standing: { methods, first }, formShown }: JoinProps) {
  const sso = useStartSso();
  // The token travels in the body of the request. No address ever holds it.
  const purpose = { purpose: "invite", token } as const;
  return (
    <>
      <LastUserWarning providers={methods.providers} verb="Join" cost=", and use up this invite" />
      <ProviderButtons methods={methods} sso={sso} purpose={purpose} verb="Join" />
      <FormError>{sso.failure}</FormError>
      {formShown ? (
        <Or />
      ) : (
        <p className="text-sm text-pretty text-ink-muted">
          People sign in to this server through {first.name}, so that is how you join: your account
          here is made from the one you have there.
        </p>
      )}
    </>
  );
}

/**
 * The ways for somebody who is not signed in to accept an invite: through a provider, or with a
 * new account and a password. Where passwords are for admins, only the provider is offered.
 *
 * The form is drawn in one place whatever changes around it, so that what somebody typed stays
 * when the server answers late, or when asking it again fails.
 */
export function InviteSignIn({ token, passwordForm }: InviteSignInProps) {
  const { standing, slow, askAgain } = useStanding();
  const form = useReveal(wantsForm(standing, slow));
  return (
    <div className="grid gap-4">
      {standing.state === "asking" && (
        <Asking formShown={form.shown}>Checking how you can join</Asking>
      )}
      {standing.state === "offered" && (
        <Join token={token} standing={standing} formShown={form.shown} />
      )}
      <FormPlace form={form}>{passwordForm}</FormPlace>
      {standing.state === "failed" && <AskAgain onAskAgain={askAgain} />}
    </div>
  );
}

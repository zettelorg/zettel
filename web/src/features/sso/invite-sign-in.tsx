import type { ReactNode } from "react";

import type { InviteToken, PasswordSignIn, ProviderName, SignInMethods } from "@/api/types";
import { FormError } from "@/ui";

import { Checking, Or, ProviderButtons } from "./parts";
import { LastUserWarning } from "./signed-out-notice";
import { useSignInMethods, useStartSso } from "./use-sign-in-methods";

export interface InviteSignInProps {
  token: InviteToken;
  passwordForm: ReactNode;
}

interface BesidesProps {
  provider: ProviderName;
  passwordForm: ReactNode;
}

/** What stands below the provider's button, by whose password this server takes. */
const besides = {
  everyone: ({ passwordForm }) => (
    <>
      <Or />
      {passwordForm}
    </>
  ),
  // A new account with a password could never sign in here, so none is offered.
  admins: ({ provider }) => (
    <p className="text-sm text-pretty text-ink-muted">
      People sign in to this server through {provider}, so that is how you join: your account here
      is made from the one you have there.
    </p>
  ),
} as const satisfies Record<PasswordSignIn, (props: BesidesProps) => ReactNode>;

interface JoinProps extends BesidesProps {
  token: InviteToken;
  methods: SignInMethods;
}

/** Joining through a provider, above the form for a new account with a password. */
function Join({ token, methods, ...rest }: JoinProps) {
  const sso = useStartSso();
  const Besides = besides[methods.password];
  // The token travels in the body of the request. No address ever holds it.
  const purpose = { purpose: "invite", token } as const;
  return (
    <div className="grid gap-4">
      <LastUserWarning providers={methods.providers} verb="Join" cost=", and use up this invite" />
      <ProviderButtons methods={methods} sso={sso} purpose={purpose} verb="Join" />
      <FormError>{sso.failure}</FormError>
      <Besides {...rest} />
    </div>
  );
}

/**
 * The ways for somebody who is not signed in to accept an invite: through a provider, or with a
 * new account and a password. Where passwords are for admins, only the provider is offered.
 */
export function InviteSignIn({ token, passwordForm }: InviteSignInProps) {
  const methods = useSignInMethods();
  if (methods.isPending) return <Checking>Checking how you can join</Checking>;
  // A server that cannot say what it offers may still take a new account with a password.
  if (methods.isError) return passwordForm;
  const [first] = methods.data.providers;
  if (first === undefined) return passwordForm;
  return (
    <Join token={token} methods={methods.data} provider={first.name} passwordForm={passwordForm} />
  );
}

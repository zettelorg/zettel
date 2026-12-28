import type { EmailAddress, PasswordInput } from "@/api/types";
import { rememberConnecting } from "@/lib/connecting";
import { Button, Callout, FormError } from "@/ui";

import { useSignInMethods, useStartSso } from "./use-sign-in-methods";

export interface ConnectToContinueProps {
  /** What was typed into the sign-in form, which the server has just found to be right. */
  email: EmailAddress;
  password: PasswordInput;
  /**
   * Called when the page is about to leave for the provider. The form forgets the password here:
   * Back would bring the page out of the browser's memory with everything that was in it.
   */
  onLeave: () => void;
}

/**
 * For the sign-in form after `password_sign_in_off`: the password is right, but this server takes
 * passwords from its admins only. So that nobody is stranded, the same password can connect the
 * account to the provider, which signs them in from then on. The password is passed on to the
 * server and kept nowhere here.
 */
export function ConnectToContinue({ email, password, onLeave }: ConnectToContinueProps) {
  const provider = useSignInMethods().data?.providers[0];
  const sso = useStartSso();
  if (provider === undefined) return null;
  const { key, name } = provider;
  const purpose = { purpose: "password_link", email, password } as const;
  return (
    <div className="grid gap-3">
      <Callout tone="warn">
        Your password is right, but on this server only admins sign in with one. Connect {name} to
        this account and sign in through it from now on. Zettel asks before anything is connected.
      </Callout>
      <FormError>{sso.failure}</FormError>
      <Button
        variant="primary"
        size="lg"
        className="w-full"
        loading={sso.busyWith === key}
        onClick={() => {
          const beforeLeaving = () => {
            rememberConnecting();
            onLeave();
          };
          sso.start({ provider: key, name, purpose, how: "assign", beforeLeaving });
        }}
      >
        Connect {name} to continue
      </Button>
    </div>
  );
}

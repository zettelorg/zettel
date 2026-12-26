import type { SsoProvider } from "@/api/types";

import { textLink } from "./parts";
import { ProviderAddress } from "./provider-address";
import { useSignInMethods } from "./use-sign-in-methods";

/** The provider's page for ending its session, if it has one that a browser may be sent to. */
function signOutPage({ sign_out_url: address }: SsoProvider): string | null {
  return address === null ? null : (ProviderAddress.read(address)?.href ?? null);
}

/**
 * For the sign-in page of somebody who has just signed out. Signing out of Zettel leaves the
 * provider's own session alone, and with it one click signs in again, which matters on a computer
 * that others use. It shows nothing for a provider without a sign-out page.
 */
export function SignedOutNotice() {
  const { data } = useSignInMethods();
  return (data?.providers ?? []).map((provider) => {
    const page = signOutPage(provider);
    if (page === null) return null;
    return (
      <p key={provider.key} className="text-sm text-pretty text-ink-muted">
        You may still be signed in to {provider.name}, and one click would then sign you in here
        again.{" "}
        <a href={page} rel="noreferrer" className={textLink}>
          Sign out of {provider.name} too
        </a>
      </p>
    );
  });
}

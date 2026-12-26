import type { SsoProvider } from "@/api/types";
import { Callout } from "@/ui";

import { textLink } from "./parts";
import { ProviderAddress } from "./provider-address";
import { useSignInMethods } from "./use-sign-in-methods";

/** The provider's page for ending its session, if it has one that a browser may be sent to. */
function signOutPage({ sign_out_url: address }: SsoProvider): string | null {
  return address === null ? null : (ProviderAddress.read(address)?.href ?? null);
}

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
          This browser may still be signed in to {name}. Until it is signed out there too, whoever
          presses its button here next is signed in as you, without a password.{" "}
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

import { useLocation } from "@tanstack/react-router";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import { AuthPage } from "@/lib/auth-page";
import { Button, FormError, Spinner } from "@/ui";

import { readAppSearch, type AppSearch } from "./app-search";
import { useSignInMethods, useStartSso } from "./use-sign-in-methods";

/** Goes to the provider at once: the person has pressed its button already, in the app. */
function OnTheWay({ search: { provider, start } }: { search: AppSearch }) {
  const { data } = useSignInMethods();
  const name = data?.providers.find(({ key }) => key === provider)?.name ?? "the sign-in provider";
  const sso = useStartSso();
  // Nobody pressed anything here, so this page does not stay in the history: it would leave again.
  const leave = () => {
    sso.start({ provider, name, purpose: start, how: "replace", inWindow: true });
  };

  const begun = useRef(false);
  const begin = useEffectEvent(leave);
  useEffect(() => {
    if (begun.current) return;
    begun.current = true;
    begin();
  }, []);

  if (sso.tried) {
    return (
      <>
        <FormError>{sso.failure ?? "This did not work."}</FormError>
        <div>
          <Button onClick={leave}>Try again</Button>
        </div>
      </>
    );
  }
  return (
    <p role="status" className="flex items-center gap-2.5 text-base text-ink">
      <Spinner label={null} className="text-accent-text" />
      Taking you to {name}…
    </p>
  );
}

/**
 * What the desktop app opens in the browser of the system, for somebody who signs in to the app.
 * This browser is signed in to nothing by it.
 */
export function AppSignInPage() {
  const text = useLocation({ select: ({ searchStr }) => searchStr });
  // Read once: the address is the app's, and nothing here changes it.
  const [search] = useState(() => readAppSearch(text));
  return (
    <AuthPage title="Sign in to the Zettel app">
      {search === null ? (
        <p className="text-base text-pretty">
          This address does not say what to do. Go back to the Zettel app, and press the button
          there again.
        </p>
      ) : (
        <OnTheWay search={search} />
      )}
    </AuthPage>
  );
}

import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { request } from "./request";

/**
 * What the sign-in page offers: whose password works, and the providers. The server answers from
 * its settings without asking a provider. It is defined here, below the features, because the
 * first code of a page asks for it next to the question of who is signed in, before the screens
 * that read it are loaded. Whoever uses it shows a failure itself, and still offers the password.
 */
export const signInMethodsQuery = queryOptions({
  queryKey: keys.signInMethods,
  queryFn: ({ signal }) => request("GET /api/auth/methods", {}, signal),
  // It changes only when the server is started with other settings.
  staleTime: 60_000,
  // A second try would hold back the password form, which needs none of this.
  retry: false,
  meta: { handles: "all" },
});

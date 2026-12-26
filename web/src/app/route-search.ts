import { safeNext } from "@/lib/local-path";

/** What the routes read from the part of an address after the question mark. */

/**
 * Why the last attempt at a provider failed, as the server wrote it into the address. The word is
 * from outside: whoever shows it checks it, and never prints it. Present without a word it is
 * still a failure, and kept as one that nothing knows.
 */
export function ssoSearch(search: Record<string, unknown>): { sso?: string } {
  if (!("sso" in search)) return {};
  return { sso: typeof search["sso"] === "string" ? search["sso"] : "unknown" };
}

/**
 * All that the login page reads from its address; anything else is dropped. `next` is where to go
 * afterwards. With `signed_out` the page waits for the person and sends nobody to a provider by
 * itself, and neither with `password`, the address to remember for a day without the provider, nor
 * with `sso`, after a failure. `with` names a provider to start at once.
 */
interface LoginSearch {
  next?: string;
  signed_out?: true;
  password?: true;
  with?: string;
  sso?: string;
}

export function loginSearch(search: Record<string, unknown>): LoginSearch {
  const next = safeNext(search["next"]);
  const provider = search["with"];
  return {
    ...(next !== null && { next: next.href }),
    ...("signed_out" in search && { signed_out: true }),
    ...("password" in search && { password: true }),
    ...(typeof provider === "string" && { with: provider }),
    ...ssoSearch(search),
  };
}

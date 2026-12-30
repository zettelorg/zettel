import { safeNext } from "@/lib/local-path";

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
 * itself, and neither with `sso`, after a failure, nor with `password`: the address to remember for
 * a day without the provider, which has the password form also where passwords are for admins.
 * `with` names a provider to start at once.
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

/** What the address of `/app-sign-in` can say. The page itself reads what it means (`app-search.ts`). */
const ofApp = ["provider", "purpose", "next", "challenge", "state", "port"] as const;

export function appSearch(
  search: Record<string, unknown>,
): Partial<Record<(typeof ofApp)[number], string | number>> {
  const said = ofApp.flatMap((name): [string, string | number][] => {
    const value = search[name];
    return typeof value === "string" || typeof value === "number" ? [[name, value]] : [];
  });
  return Object.fromEntries<string | number>(said);
}

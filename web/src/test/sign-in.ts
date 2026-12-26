import type { SignInMethods } from "../api/types";

/**
 * The answer of `GET /api/auth/methods` on a server without a provider: every page that offers a
 * sign-in asks for it first, and shows its form only then.
 */
export function passwordOnly(): SignInMethods {
  return { password: "everyone", new_accounts: "invited", providers: [], redirect_to: null };
}

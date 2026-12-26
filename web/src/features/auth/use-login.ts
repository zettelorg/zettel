import { useQuery } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import type { SubmitEvent } from "react";

import type { Problem } from "@/api/form-problem";
import { request } from "@/api/request";
import { signInMethodsQuery } from "@/api/sign-in-methods";
import type { LoginRequest } from "@/api/types";
import { completeSignIn } from "@/app/session";

import { fieldText } from "./form";
import { useFormRequest } from "./use-form-request";

const inputs = { email: "email", password: "password" } as const;

const own = {
  invalid_credentials: "That email address and password do not match. Check both, then try again.",
};

/** What is typed into the form. */
type Typed = Omit<LoginRequest, "kind">;

/** What the server need not be asked about. */
function missingIn({ email, password }: Typed): Problem<"email" | "password"> | null {
  if (email === "") return { at: "email", message: "Enter your email address." };
  if (password === "") return { at: "password", message: "Enter your password." };
  return null;
}

/**
 * Signs in with a password, on the sign-in page and in the dialog above a page alike. What happens
 * to the page afterwards is `completeSignIn`'s business, and `signedIn` is called once it is
 * through. The routes then look again at who may see them, which leads on from the sign-in page.
 */
export function useLogin(signedIn?: () => void) {
  const router = useRouter();
  const form = useFormRequest({
    inputs,
    own,
    send: (typed: Typed) =>
      request("POST /api/auth/login", { body: { ...typed, kind: "browser" } }),
    done: async (me) => {
      await completeSignIn(me);
      signedIn?.();
      await router.invalidate();
    },
  });

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const email = fieldText(data, "email").trim();
    // Not trimmed: a password may begin or end with a space.
    const password = fieldText(data, "password");
    const missing = missingIn({ email, password });
    if (missing === null) form.send({ email, password });
    else form.refuse(missing);
  };

  // The password is right, and this server takes none from this account. Where a provider is
  // known, what offers the way on says so, and needs what was typed once more. Where none is, as
  // when the server could not say what it offers, the refusal is said like any other.
  // Read, not asked for: the sign-in options around this form ask, and ask again after a failure.
  const known = useQuery({ ...signInMethodsQuery, enabled: false });
  const providers = known.data?.providers ?? [];
  const connectable = form.failure === "password_sign_in_off" && providers.length > 0;
  const refused = connectable ? (form.sent ?? null) : null;
  return { ...form, problem: refused === null ? form.problem : null, refused, submit };
}

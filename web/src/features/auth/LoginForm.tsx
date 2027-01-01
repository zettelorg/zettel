import { useEffect, type RefObject } from "react";

import { messageAt } from "@/api/form-problem";
import { ConnectToContinue } from "@/features/sso";
import { FormError, PasswordField, TextField } from "@/ui";

import { focusShown } from "@/lib/focus";
import { SubmitButton } from "./AuthPage";
import { useLogin } from "./use-login";

export interface LoginFormProps {
  /** The address to start with, for someone who was signed in a moment ago. */
  email?: string;
  /**
   * Given by a dialog that wants typing to start at the password, for somebody whose address is
   * known. A page of its own leaves focus where the browser put it.
   */
  passwordRef?: RefObject<HTMLInputElement | null>;
  /** Called once the person is signed in. */
  onSignedIn?: () => void;
}

/** Email address and password. The fields are named for password managers. */
export function LoginForm({ email = "", passwordRef, onSignedIn }: LoginFormProps) {
  const { attach, submit, problem, pending, waiting, refused, forget } = useLogin(onSignedIn);
  // The form can come after the dialog around it, once the server has said what it offers: the
  // dialog has given out its first focus by then.
  useEffect(() => {
    focusShown(passwordRef?.current);
  }, [passwordRef]);
  return (
    <form ref={attach} onSubmit={submit} noValidate className="grid gap-4">
      <TextField
        label="Email address"
        name="email"
        type="email"
        autoComplete="username"
        autoCapitalize="none"
        spellCheck={false}
        defaultValue={email}
        error={messageAt(problem, "email")}
      />
      <PasswordField
        label="Password"
        name="password"
        autoComplete="current-password"
        error={messageAt(problem, "password")}
        ref={passwordRef}
      />
      <FormError>{messageAt(problem, "form")}</FormError>
      {refused !== null && <ConnectToContinue {...refused} onLeave={forget} />}
      <SubmitButton pending={pending} waiting={waiting}>
        Sign in
      </SubmitButton>
    </form>
  );
}

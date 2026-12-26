import type { Ref } from "react";

import { messageAt } from "@/api/form-problem";
import { FormError, PasswordField, TextField } from "@/ui";

import { SubmitButton } from "./AuthPage";
import { useLogin } from "./use-login";

export interface LoginFormProps {
  /** The address to start with, for someone who was signed in a moment ago. */
  email?: string;
  passwordRef?: Ref<HTMLInputElement>;
  /** Called once the person is signed in. */
  onSignedIn?: () => void;
}

/** Email address and password. The fields are named for password managers. */
export function LoginForm({ email = "", passwordRef, onSignedIn }: LoginFormProps) {
  const { attach, submit, problem, pending, waiting } = useLogin(onSignedIn);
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
      <SubmitButton pending={pending} waiting={waiting}>
        Sign in
      </SubmitButton>
    </form>
  );
}

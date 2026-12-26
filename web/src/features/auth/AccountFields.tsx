import { messageAt, type Problem } from "@/api/form-problem";
import { newPasswordProblem, newPasswordRule } from "@/lib/new-password";
import { PasswordField, TextField } from "@/ui";

import { fieldText } from "./form";

/** The inputs of a new account, by the names the server has for them. */
export type AccountInput = "display_name" | "email" | "password";

export interface NewAccount {
  display_name: string;
  email: string;
  password: string;
}

/** What was typed into `AccountFields`. Names and addresses lose the spaces around them. */
export function readAccount(data: FormData): NewAccount {
  return {
    display_name: fieldText(data, "display_name").trim(),
    email: fieldText(data, "email").trim(),
    // Exactly as typed: a password may begin or end with a space.
    password: fieldText(data, "password"),
  };
}

/** What the server need not be asked about, or `null`. */
export function accountProblem(account: NewAccount): Problem<AccountInput> | null {
  if (account.display_name === "") return { at: "display_name", message: "Enter your name." };
  if (account.email === "") return { at: "email", message: "Enter your email address." };
  const password = newPasswordProblem(account.password);
  return password === null ? null : { at: "password", message: password };
}

/**
 * Name, email address and a new password: whoever sets the server up and whoever joins by an
 * invite fill in the same three. A password manager takes the address for the user name and offers
 * to make the password.
 */
export function AccountFields({ problem }: { problem: Problem<string> | null }) {
  return (
    <>
      <TextField
        label="Your name"
        name="display_name"
        autoComplete="name"
        description="Shown next to what you write."
        error={messageAt(problem, "display_name")}
      />
      <TextField
        label="Email address"
        name="email"
        type="email"
        autoComplete="username"
        autoCapitalize="none"
        spellCheck={false}
        description="You sign in with it."
        error={messageAt(problem, "email")}
      />
      <PasswordField
        label="Password"
        name="password"
        autoComplete="new-password"
        description={newPasswordRule}
        error={messageAt(problem, "password")}
      />
    </>
  );
}

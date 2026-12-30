import { useState, type SyntheticEvent } from "react";

import { messageAt } from "@/api/form-problem";
import { useMe } from "@/app/session";
import { problemIn, Section } from "@/features/settings";
import { newPasswordProblem, newPasswordRule } from "@/lib/new-password";
import { SecretText } from "@/lib/secret-text";
import { Button, FormError, PasswordField } from "@/ui";

import { passwordRefusals, useChangePassword } from "./use-security";

/** The current password and a new one. Changing it signs every other device out. */
export function PasswordSection() {
  const me = useMe();
  const [current, setCurrent] = useState(SecretText.none);
  const [next, setNext] = useState(SecretText.none);
  // What is wrong with the new password, found here before the server is asked.
  const [found, setFound] = useState<string | null>(null);
  const change = useChangePassword();
  const problem = problemIn(
    change.error,
    // A wrong password is about the first field, whether or not the server names it.
    {
      inputs: { current: "current", new: "new" },
      about: { invalid_credentials: "current" },
      unknown: change.lost,
    },
    passwordRefusals,
  );

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (change.isPending) return;
    const wrong = newPasswordProblem(next.expose());
    setFound(wrong);
    if (wrong !== null) return;
    change.mutate(
      { current: current.expose(), new: next.expose() },
      {
        onSuccess: () => {
          setCurrent(SecretText.none);
          setNext(SecretText.none);
        },
      },
    );
  };

  return (
    <Section
      title="Password"
      description="Changing it signs you out on every other device. API tokens keep working: revoke those in each workspace's settings."
    >
      <form noValidate onSubmit={submit} className="flex max-w-md flex-col gap-4">
        {/* For password managers, which file the new password under this address. */}
        <input
          type="text"
          name="username"
          autoComplete="username"
          value={me.email}
          readOnly
          hidden
        />
        <PasswordField
          label="Current password"
          autoComplete="current-password"
          value={current}
          onValueChange={setCurrent}
          error={messageAt(problem, "current")}
        />
        <PasswordField
          label="New password"
          autoComplete="new-password"
          value={next}
          onValueChange={(value) => {
            setNext(value);
            setFound(null);
          }}
          description={newPasswordRule}
          error={found ?? messageAt(problem, "new")}
        />
        <FormError>{messageAt(problem, "form")}</FormError>
        <div className="flex flex-wrap items-center gap-3">
          <Button
            type="submit"
            variant="primary"
            loading={change.isPending}
            disabled={current.isEmpty || next.isEmpty}
          >
            Change password
          </Button>
          <p role="status" className="min-w-0 flex-1 basis-64 text-sm text-ink-muted">
            {change.isSuccess &&
              current.isEmpty &&
              "Password changed. Other sessions are signed out. API tokens and connected sign-ins stay: check the sign-ins below, and the tokens in each workspace's settings."}
          </p>
        </div>
      </form>
    </Section>
  );
}

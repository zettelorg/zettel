import { useState, type SyntheticEvent } from "react";

import { errorCode } from "@/api/errors";
import { useMe } from "@/app/session";
import { errorAt, errorBeside, failureOf, refusals, Section } from "@/features/settings";
import { Button, FormError, PasswordField } from "@/ui";

import { useChangePassword } from "./use-security";

const shortest = 10;

const known = refusals([
  "invalid_credentials",
  "That is not your current password. Check it and try again.",
]);

/** A wrong password is about the first field, whether or not the server names it. */
function failureIn(error: unknown) {
  const failure = failureOf(error, known);
  const wrongPassword = errorCode(error) === "invalid_credentials";
  return failure !== null && wrongPassword ? { ...failure, field: "current" } : failure;
}

/** The current password and a new one. Changing it signs every other device out. */
export function PasswordSection() {
  const me = useMe();
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [tooShort, setTooShort] = useState(false);
  const change = useChangePassword();
  const failure = failureIn(change.error);

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (change.isPending) return;
    if (next.length < shortest) {
      setTooShort(true);
      return;
    }
    change.mutate(
      { current, new: next },
      {
        onSuccess: () => {
          setCurrent("");
          setNext("");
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
          error={errorAt(failure, "current")}
        />
        <PasswordField
          label="New password"
          autoComplete="new-password"
          value={next}
          onValueChange={(value) => {
            setNext(value);
            setTooShort(false);
          }}
          description={`At least ${shortest} characters.`}
          error={tooShort ? `Use at least ${shortest} characters.` : errorAt(failure, "new")}
        />
        <FormError>{errorBeside(failure, ["current", "new"])}</FormError>
        <div className="flex flex-wrap items-center gap-3">
          <Button
            type="submit"
            variant="primary"
            loading={change.isPending}
            disabled={current === "" || next === ""}
          >
            Change password
          </Button>
          <p role="status" className="text-sm text-ink-muted">
            {change.isSuccess &&
              current === "" &&
              "Password changed. Your other devices were signed out."}
          </p>
        </div>
      </form>
    </Section>
  );
}

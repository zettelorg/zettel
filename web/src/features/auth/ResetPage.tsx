import { Link } from "@tanstack/react-router";

import { messageAt } from "@/api/form-problem";
import type { ResetAccount, ResetToken } from "@/api/types";
import { newPasswordRule } from "@/lib/new-password";
import { FormError, PasswordField } from "@/ui";
import { AuthPage, textLink } from "@/lib/auth-page";

import { ActionLink, SubmitButton } from "./AuthPage";
import { linkKey, type LinkToken } from "./fragment-token";
import { resetLink, useReset } from "./use-reset";

const backToSignIn = (
  <p>
    <Link to="/login" className={textLink}>
      Back to sign in
    </Link>
  </p>
);

type Reset = ReturnType<typeof useReset>;

function ResetForm({ attach, submit, problem, pending, waiting }: Reset) {
  return (
    <AuthPage
      title="Choose a new password"
      lead={
        <p>
          Changing it signs you out everywhere, deletes your API tokens and cancels the invites you
          made that are still open. If the account is connected to a sign-in provider, it is
          disconnected as well.
        </p>
      }
      footer={backToSignIn}
    >
      <form ref={attach} onSubmit={submit} noValidate className="grid gap-4">
        <PasswordField
          label="New password"
          name="password"
          autoComplete="new-password"
          description={newPasswordRule}
          error={messageAt(problem, "password")}
        />
        <FormError>{messageAt(problem, "form")}</FormError>
        <SubmitButton pending={pending} waiting={waiting}>
          Change password
        </SubmitButton>
      </form>
    </AuthPage>
  );
}

/** What else the reset did, which nobody would guess. */
const alsoDone =
  "You were signed out everywhere, your API tokens were deleted too, and the invites you had made that were still open were cancelled. If the account was connected to a sign-in provider, it no longer is.";

/**
 * The password is set. Whether that is a way in depends on the account, which the server says
 * only once: `null` when that got lost on the way.
 */
function Changed({ account }: { account: ResetAccount | null }) {
  switch (account) {
    case null:
    case "enabled":
      return (
        <AuthPage
          title="Your password is changed"
          lead={
            <p>
              {alsoDone} Sign in with the new password, then connect the provider again on the
              security page of your account, and make new tokens and invites where you need them.
              {account === null &&
                " If it does not let you in, your account is disabled: ask an admin of this server."}
            </p>
          }
        >
          {/* Where only admins sign in with a password, no other address has the form for it. */}
          <ActionLink to="/login" search={{ password: true }}>
            Sign in
          </ActionLink>
        </AuthPage>
      );
    case "disabled":
      // No button to sign in: it would only fail.
      return (
        <AuthPage
          title="Your new password is set"
          lead={
            <>
              <p>
                Your account is disabled, so an admin of this server has to enable it before you can
                sign in. Ask one of them: the new password works from then on.
              </p>
              <p>{alsoDone}</p>
            </>
          }
        />
      );
  }
}

function UnusableLink({ title, children }: { title: string; children: string }) {
  return <AuthPage title={title} lead={<p>{children}</p>} footer={backToSignIn} />;
}

function Reset({ link }: { link: LinkToken<ResetToken> }) {
  const reset = useReset(link.status === "present" ? link.token : null);

  if (reset.answer !== undefined) return <Changed account={reset.answer.account} />;
  if (reset.failure === "already_done") return <Changed account={null} />;
  if (reset.failure === "link_invalid") {
    return (
      <UnusableLink title="This reset link no longer works">
        It was used already, a newer link replaced it, or it is over a day old. Ask an admin of this
        server for a new one.
      </UnusableLink>
    );
  }
  if (link.status !== "present") {
    return (
      <UnusableLink title="This reset link is not complete">
        Copy the whole link, up to its last character, and open it again. If that does not help, ask
        an admin of this server for a new one.
      </UnusableLink>
    );
  }
  return <ResetForm {...reset} />;
}

/** `/reset`: reached by a link that an admin of the server made for somebody. */
export function ResetPage() {
  const link = resetLink.useToken();
  return <Reset key={linkKey(link)} link={link} />;
}

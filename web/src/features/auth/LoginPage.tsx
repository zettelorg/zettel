import { useSearch } from "@tanstack/react-router";

import { SignedOutNotice, SignInOptions } from "@/features/sso";
import { signOutOwed } from "@/lib/signed-out";
import { Callout } from "@/ui";
import { AuthPage } from "@/lib/auth-page";

import { CodeLine, HowToGetAnAccount } from "./AuthPage";
import { LoginForm } from "./LoginForm";

/** Nobody can reset a password or make an account by themselves, so the page says who can. */
function ForgotPassword() {
  return (
    <details className="group text-sm text-ink-muted">
      <summary className="w-fit cursor-pointer rounded-xs font-medium text-accent-text underline-offset-[3px] hover:underline">
        Forgot your password?
      </summary>
      <p className="mt-2 text-pretty">
        Ask an admin of this server for a reset link. If you run the server yourself, this prints
        one:
      </p>
      <div className="mt-1.5">
        <CodeLine>zettel reset-link you@example.org</CodeLine>
      </div>
    </details>
  );
}

export function LoginPage() {
  const { next, signed_out: signedOut, sso } = useSearch({ from: "/login" });
  // Somebody whom the provider knows and this server does not is told by the sign-in options
  // already to ask for an invite.
  const told = sso === "no_account";
  // A sign-out that the server has not confirmed. The page that asked who is signed in has just
  // tried to tell it again.
  const owed = signOutOwed();
  return (
    <AuthPage title="Sign in" footer={told ? null : <HowToGetAnAccount />}>
      {owed ? (
        <Callout tone="warn" title="You are signed out in this browser">
          The server could not be told, and may still hold your session. This browser ends it as
          soon as it reaches the server again; until then, nobody is signed in here.
        </Callout>
      ) : (
        signedOut === true && <Callout tone="ok">You are signed out of Zettel.</Callout>
      )}
      {signedOut === true && <SignedOutNotice />}
      <SignInOptions
        place="page"
        proof="any"
        returnTo={next ?? "/"}
        passwordForm={
          <>
            <LoginForm />
            <ForgotPassword />
          </>
        }
      />
    </AuthPage>
  );
}

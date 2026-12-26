import { useSearch } from "@tanstack/react-router";

import { Callout } from "@/ui";

import { AuthPage, CodeLine } from "./AuthPage";
import { LoginForm } from "./LoginForm";
import { SignedOutNotice, SignInOptions } from "./sso";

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
  const { next, signed_out: signedOut } = useSearch({ from: "/login" });
  return (
    <AuthPage
      title="Sign in"
      footer={<p>No account yet? Accounts are made from invite links. Ask someone who is here.</p>}
    >
      {signedOut === true && (
        <>
          <Callout tone="ok">You are signed out.</Callout>
          <SignedOutNotice />
        </>
      )}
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

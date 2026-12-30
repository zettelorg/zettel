import { CatchBoundary, Outlet, useLocation } from "@tanstack/react-router";
import { X } from "lucide-react";
import { lazy, Suspense } from "react";

import { BodyQuestions } from "@/editor";
import { hasTabs } from "@/lib/desktop";
import { IconButton } from "@/ui";

import { useSession } from "./session";
import { signInPrompt, useSignInPrompt } from "./sign-in-prompt";

const SignInDialog = lazy(async () => ({
  default: (await import("@/features/auth")).SignInDialog,
}));

/**
 * In place of the dialog when its code cannot be loaded, as after an upgrade of the server. It is
 * part of the first chunk. The link opens a tab of its own, which tells this one when it is done,
 * so the page and what was typed into it stay. Where there are no tabs, in the desktop app, it
 * leads this window to the sign-in and back to this address.
 */
function SignInNotice() {
  const here = useLocation({ select: ({ href }) => href });
  const tabs = hasTabs();
  const session = useSession();
  // An admin may have nothing but a password, for which the page may have no form at another address.
  const isAdmin = session.state === "authenticated" && session.me.instance_role === "admin";
  return (
    <div
      role="alert"
      className="fixed inset-x-2 bottom-[max(0.5rem,var(--safe-bottom))] z-60 mx-auto flex max-w-md items-center gap-3 rounded-md border border-line bg-surface py-2 pr-2 pl-3.5 text-sm text-ink shadow-md"
    >
      <p className="min-w-0 flex-1">
        Your session has ended.{" "}
        <a
          href={`/login?next=${encodeURIComponent(here)}${isAdmin ? "&password" : ""}`}
          target={tabs ? "_blank" : undefined}
          rel="noopener"
          className="rounded-xs font-medium text-accent-text underline underline-offset-[3px]"
        >
          Sign in{tabs && " in a new tab"}
        </a>{" "}
        to go on here.
      </p>
      <IconButton icon={X} label="Close" size="sm" onClick={signInPrompt.close} />
    </div>
  );
}

/** Around every screen. The sign-in dialog opens above whichever is shown, which stays mounted. */
export function RootLayout() {
  const proof = useSignInPrompt();
  return (
    <>
      <Outlet />
      {/* Asked over any screen, the ones for signing in included. */}
      <BodyQuestions />
      {proof !== null && (
        <CatchBoundary getResetKey={() => "sign-in"} errorComponent={SignInNotice}>
          <Suspense>
            <SignInDialog proof={proof} onClose={signInPrompt.close} />
          </Suspense>
        </CatchBoundary>
      )}
    </>
  );
}

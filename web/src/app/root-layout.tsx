import { Outlet } from "@tanstack/react-router";
import { lazy, Suspense } from "react";

import { signInPrompt, useSignInPrompt } from "./sign-in-prompt";

const SignInDialog = lazy(async () => ({
  default: (await import("@/features/auth")).SignInDialog,
}));

/** Around every screen. The sign-in dialog opens above whichever is shown, which stays mounted. */
export function RootLayout() {
  const askToSignIn = useSignInPrompt();
  return (
    <>
      <Outlet />
      {askToSignIn && (
        <Suspense>
          <SignInDialog onClose={signInPrompt.close} />
        </Suspense>
      )}
    </>
  );
}

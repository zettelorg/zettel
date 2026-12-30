import { createRoute, lazyRouteComponent, redirect } from "@tanstack/react-router";

import * as code from "./code";
import { appSearch, loginSearch } from "./login-search";
import { forgetCopies } from "./persist";
import { queryClient } from "./query-client";
import { root } from "./root-route";

/**
 * The screens that stand outside the shell and ask for nobody to be signed in: the ways into an account.
 */

const setup = createRoute({
  getParentRoute: () => root,
  path: "/setup",
  component: lazyRouteComponent(code.auth, "SetupPage"),
});

const login = createRoute({
  getParentRoute: () => root,
  path: "/login",
  validateSearch: loginSearch,
  beforeLoad: ({ context, search }) => {
    // A provider's sign-in ended at a disabled account: what this browser kept of it goes.
    if (search.sso === "account_disabled") void forgetCopies();
    const { state } = context.session;
    if (state === "setup_required") throw redirect({ to: "/setup" });
    if (state !== "authenticated") return;
    // Still signed in, so nobody sees the sign-in page that would say why signing in again failed.
    const { sso: failure } = search;
    if (failure !== undefined) {
      void code
        .sso()
        .then(({ announceFailure }) => announceFailure(failure, queryClient))
        .catch(() => undefined);
    }
    throw redirect({ href: search.next ?? "/" });
  },
  component: lazyRouteComponent(code.auth, "LoginPage"),
});

const reset = createRoute({
  getParentRoute: () => root,
  path: "/reset",
  component: lazyRouteComponent(code.auth, "ResetPage"),
});

const invite = createRoute({
  getParentRoute: () => root,
  path: "/invite",
  component: lazyRouteComponent(code.auth, "InvitePage"),
});

/** The question before an account is connected. Whoever comes with a password is not signed in yet. */
const connect = createRoute({
  getParentRoute: () => root,
  path: "/connect",
  component: lazyRouteComponent(code.sso, "ConnectPage"),
});

/**
 * What the desktop app opens in the browser of the system, to sign in there for the app, and the
 * question before the app is let in. Who is signed in in the browser has nothing to do with it.
 */
const appSignIn = createRoute({
  getParentRoute: () => root,
  path: "/app-sign-in",
  validateSearch: appSearch,
  component: lazyRouteComponent(code.sso, "AppSignInPage"),
});

const appQuestion = createRoute({
  getParentRoute: () => root,
  path: "/app-sign-in/question",
  component: lazyRouteComponent(code.sso, "AppQuestionPage"),
});

export const entrances = [setup, login, reset, invite, connect, appSignIn, appQuestion] as const;

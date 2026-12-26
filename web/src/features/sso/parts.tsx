import type { ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type { PasswordSignIn, SignInMethods, StartSso } from "@/api/types";
import { Button, FormError, Skeleton, VisuallyHidden, type ButtonVariant } from "@/ui";

import type { useStartSso } from "./use-sign-in-methods";

/** A link, or a button that reads as one, in a line of text. */
export const textLink =
  "rounded-xs font-medium text-accent-text underline underline-offset-[3px] hover:decoration-2";

/** Between two complete ways to do the same thing. */
export function Or() {
  return (
    <div className="flex items-center gap-3 text-xs text-ink-muted">
      <span aria-hidden="true" className="h-px flex-1 bg-line" />
      or
      <span aria-hidden="true" className="h-px flex-1 bg-line" />
    </div>
  );
}

/**
 * In place of the ways to sign in while the server is asked which there are. Nothing is offered
 * before the answer: a form that showed first would move, or fold away, under somebody's hands.
 */
export function Checking({ children }: { children: ReactNode }) {
  return (
    <div aria-busy="true" className="grid gap-4">
      <VisuallyHidden>{children}</VisuallyHidden>
      <Skeleton shape="block" className="h-control-lg" />
      <Skeleton shape="block" className="h-field" />
      <Skeleton shape="block" className="h-field" />
    </div>
  );
}

/**
 * How much a provider's button stands out. Where it is the one way on the screen it is the main
 * action. Next to a password form it is not, because that form's own button is: a screen has one.
 */
const weights = {
  admins: "primary",
  everyone: "outline",
} as const satisfies Record<PasswordSignIn, ButtonVariant>;

export interface ProviderButtonsProps {
  methods: SignInMethods;
  /** The trip these buttons start, from `useStartSso`. */
  sso: Pick<ReturnType<typeof useStartSso>, "busyWith" | "start">;
  purpose: StartSso;
  /** What the buttons do, before the provider's name: "Continue with authentik". */
  verb: "Continue" | "Join";
}

/**
 * A button for each provider, as wide as the form they stand above. Pressing one leaves for the
 * provider, and Back returns here. While one is on its way it is busy and the others wait.
 */
export function ProviderButtons({ methods, sso, purpose, verb }: ProviderButtonsProps) {
  return (
    <div className="grid gap-2">
      {methods.providers.map(({ key, name }) => (
        <Button
          key={key}
          variant={weights[methods.password]}
          size="lg"
          className="w-full"
          loading={sso.busyWith === key}
          disabled={sso.busyWith !== null}
          onClick={() => sso.start({ provider: key, name, purpose, how: "assign" })}
        >
          {verb} with {name}
        </Button>
      ))}
    </div>
  );
}

export interface LoadFailureProps {
  /** What could not be loaded: "your sign-in methods". */
  what: string;
  error: unknown;
  retrying: boolean;
  onRetry: () => void;
}

/** In place of what could not be loaded, with the way to ask for it again. */
export function LoadFailure({ what, error, retrying, onRetry }: LoadFailureProps) {
  return (
    <div className="flex flex-col items-start gap-3">
      <FormError>
        Could not load {what}. {errorMessage(error)}
      </FormError>
      <Button loading={retrying} onClick={onRetry}>
        Try again
      </Button>
    </div>
  );
}

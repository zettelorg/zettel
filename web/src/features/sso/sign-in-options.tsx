import { ChevronRight } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import type { PasswordSignIn, ProviderName, StartSso } from "@/api/types";
import { textLink } from "@/lib/auth-page";
import { choseToStay, signedOutHere } from "@/lib/signed-out";
import { Button, cx, FormError, Icon, Spinner } from "@/ui";

import { useSignInAddress, type Place, type SignInAddress } from "./address";
import { useAutomaticStart } from "./automatic";
import { FailureNotice } from "./failures";
import { AskAgain, Asking, FormPlace, Or, ProviderButtons } from "./parts";
import { returnPath } from "./return-path";
import { LastUserWarning } from "./signed-out-notice";
import { methodsOf, providerNameOf, useStanding, type Standing } from "./standing";
import { useEver, useReveal } from "./use-reveal";
import { useStartSso } from "./use-sign-in-methods";

/** `fresh`: the provider has to ask who it is now, also of somebody it still knows. */
export type SignInProof = "any" | "fresh";

export interface SignInOptionsProps {
  /** The dialog never goes to the provider by itself. */
  place: Place;
  /** `fresh` after `reauthenticate`: the provider has to ask who it is. */
  proof: SignInProof;
  /** Where to go afterwards, a path in this app. */
  returnTo: string;
  passwordForm: ReactNode;
}

const purposes = {
  any: "sign_in",
  fresh: "again",
} as const satisfies Record<SignInProof, StartSso["purpose"]>;

/** On its way to the provider without a click. The page says so, and how to stay. */
function OnTheWay({ name, onStay }: { name: ProviderName; onStay: () => void }) {
  return (
    <div className="grid justify-items-center gap-3 py-3">
      <p role="status" className="flex items-center gap-2.5 text-base text-ink">
        <Spinner label={null} className="text-accent-text" />
        Taking you to {name}…
      </p>
      <Button onClick={onStay}>Stay here</Button>
    </div>
  );
}

/** Whether the password form shows without being asked for, next to a provider. */
const formBeside = {
  everyone: true,
  admins: false,
} as const satisfies Record<PasswordSignIn, boolean>;

/**
 * Whether the page puts the password form on the screen. It never waits for the server for
 * long: a password must work on a day when everything else about signing in does not.
 * `slow`: the server has taken long enough that the form shows without its answer.
 */
function wantsForm(address: SignInAddress, standing: Standing, slow: boolean): boolean {
  if (address.password) return true;
  switch (standing.state) {
    case "asking":
      return slow;
    case "failed":
    case "plain":
      return true;
    case "offered":
      // Where the form is folded away, a failure whose way on is the password opens it.
      return formBeside[standing.methods.password] || address.failure?.next === "password";
  }
}

interface FoldProps {
  open: boolean;
  /** The element that holds the form. */
  controls: string;
  provider: ProviderName;
  /** The password is the way on after what just failed: it connects an account that exists. */
  connects: boolean;
  onToggle: () => void;
}

/** Where only admins sign in with a password, the form is out of the way and one click from there. */
function Fold({ open, controls, provider, connects, onToggle }: FoldProps) {
  return (
    <div className="grid gap-3">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={controls}
        onClick={onToggle}
        className={cx(textLink, "inline-flex items-center gap-1 justify-self-start text-sm")}
      >
        <Icon
          icon={ChevronRight}
          size="sm"
          className={cx("transition-transform", open && "rotate-90")}
        />
        Sign in with a password
      </button>
      {open && (
        <p className="text-sm text-pretty text-ink-muted">
          {connects
            ? `Only admins of this server sign in with a password, but your password still does one thing: it connects the account you have to ${provider}.`
            : `Only admins of this server sign in with a password. Everyone else uses ${provider}.`}
        </p>
      )}
    </div>
  );
}

/** What stands between the provider and the password form, by whose password the server takes. */
const dividers = {
  everyone: () => <Or />,
  admins: (fold) => <Fold {...fold} />,
} as const satisfies Record<PasswordSignIn, (fold: FoldProps) => ReactNode>;

interface ChoicesProps extends Pick<SignInOptionsProps, "place" | "passwordForm"> {
  address: SignInAddress;
  standing: Standing;
  sso: ReturnType<typeof useStartSso>;
  purpose: StartSso;
  form: ReturnType<typeof useReveal>;
  onAskAgain: () => void;
}

/** The provider's buttons, with what has to be said about pressing them here. */
function Providers({ place, address, standing, sso, purpose }: ChoicesProps) {
  if (standing.state !== "offered") return null;
  const { methods, first } = standing;
  // On the sign-in page, unless its address says that the person signed out just now: the page
  // then tells them what that leaves open. A dialog is for somebody who is still at work. And not
  // next to a failure at the provider, which is the news then and must not be one of two boxes.
  const warns = place === "page" && !address.signedOut && address.failure === null;
  return (
    <>
      {warns && <LastUserWarning providers={methods.providers} verb="Continue" />}
      <div className="grid gap-2">
        <ProviderButtons methods={methods} sso={sso} purpose={purpose} verb="Continue" />
        {place === "dialog" && (
          <p className="text-xs text-pretty text-ink-muted">
            Continuing leaves this page for {first.name} and returns to it afterwards. What you have
            not saved here is lost.
          </p>
        )}
      </div>
    </>
  );
}

/**
 * Everything there is to choose from. The password form is drawn in one place whatever changes
 * around it, so that what somebody typed stays when the server answers late, or differently.
 */
function Choices(props: ChoicesProps) {
  const { passwordForm, address, standing, sso, form, onAskAgain } = props;
  const formId = useId();
  const name = providerNameOf(standing);
  return (
    <>
      {standing.state === "asking" ? (
        <Asking formShown={form.shown}>Checking how you can sign in</Asking>
      ) : (
        <FailureNotice words={address.failure} provider={name} />
      )}
      <Providers {...props} />
      <FormError>{sso.failure}</FormError>
      {standing.state === "offered" &&
        dividers[standing.methods.password]({
          open: form.shown,
          controls: formId,
          provider: name,
          connects: address.failure?.next === "password",
          onToggle: form.toggle,
        })}
      <FormPlace id={formId} form={form}>
        {passwordForm}
      </FormPlace>
      {standing.state === "failed" && <AskAgain onAskAgain={onAskAgain} />}
    </>
  );
}

/**
 * The ways to sign in, on the sign-in page and in the dialog above a page: the provider first,
 * then the password form, folded away where only admins may use it. On a server without a provider
 * it is the password form and nothing else.
 */
export function SignInOptions({ place, proof, returnTo, passwordForm }: SignInOptionsProps) {
  const { standing, slow, askAgain } = useStanding();
  const address = useSignInAddress(place);
  const sso = useStartSso();
  const group = useRef<HTMLDivElement>(null);
  const [stayed, setStayed] = useState(false);

  const form = useReveal(wantsForm(address, standing, slow));
  const purpose = { purpose: purposes[proof], return_to: returnPath(returnTo) };

  // Not `form.shown`: with a provider next to it, the form shows in the same moment the server
  // answers, and that is no reason to stay.
  const formCameFirst = useEver(slow || standing.state === "failed");
  const methods = methodsOf(standing);
  const arrival = methods && {
    place,
    address,
    signedOut: signedOutHere(),
    stayed: choseToStay(),
    formCameFirst,
    methods,
  };
  const automatic = useAutomaticStart(
    arrival,
    (provider) => {
      // Nobody pressed anything, so this page does not stay in the history: Back would land on
      // a page that leaves again.
      sso.start({ provider: provider.key, name: provider.name, purpose, how: "replace" });
    },
    sso.tried,
  );

  // The button that had focus is gone. What takes its place says what the choice is now.
  useEffect(() => {
    if (stayed) group.current?.focus();
  }, [stayed]);

  if (automatic.going !== null) {
    const stay = () => {
      sso.stay();
      automatic.stay();
      setStayed(true);
    };
    return <OnTheWay name={automatic.going.name} onStay={stay} />;
  }
  return (
    <div
      ref={group}
      role="group"
      aria-label="Ways to sign in"
      tabIndex={-1}
      className="grid gap-4 outline-none"
    >
      <Choices
        place={place}
        passwordForm={passwordForm}
        address={address}
        standing={standing}
        sso={sso}
        purpose={purpose}
        form={form}
        onAskAgain={askAgain}
      />
    </div>
  );
}

import { Link } from "@tanstack/react-router";
import { useEffect, useRef, useState, type ReactNode } from "react";

import type { PasswordSignIn, ProviderName, StartSso } from "@/api/types";
import { textLink } from "@/lib/auth-page";
import { useConnecting } from "@/lib/connecting";
import { desktopApp } from "@/lib/desktop";
import { choseToStay, signedOutHere } from "@/lib/signed-out";
import { Button, FormError, Spinner } from "@/ui";

import { focusStill } from "@/lib/focus";
import { useSignInAddress, type Place, type SignInAddress } from "./address";
import { useAutomaticStart } from "./automatic";
import { FailureNotice, failureWords } from "./failures";
import { GoOnInBrowser } from "./go-on";
import { AskAgain, Asking, FormPlace, Or, ProviderButtons } from "./parts";
import { returnPath } from "./return-path";
import { LastUserWarning } from "./signed-out-notice";
import { StillConnecting } from "./still-connecting";
import { methodsOf, providerNameOf, useStanding, type Standing } from "./standing";
import { useEver } from "./use-reveal";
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
  /**
   * The page below the dialog is an admin's. Going to a provider would cost them what they have not
   * saved, and most have a password that works on every server. Not whoever is one only by a group of
   * the provider: nothing here tells the two apart, and they are told after they have typed it.
   */
  forAdmin?: boolean;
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

/**
 * Whether the password form shows next to a provider, to somebody nobody knows yet. Where only
 * admins may use it, the page does not mention it: they open `/login?password`.
 */
const formBeside = {
  everyone: true,
  admins: false,
} as const satisfies Record<PasswordSignIn, boolean>;

/**
 * Whether the page puts the password form on the screen. It never waits for the server for
 * long: a password must work on a day when everything else about signing in does not.
 * `slow`: the server has taken long enough that the form shows without its answer.
 */
function wantsForm(
  { address, forAdmin }: { address: SignInAddress; forAdmin: boolean },
  standing: Standing,
  slow: boolean,
): boolean {
  if (address.password || forAdmin) return true;
  switch (standing.state) {
    case "asking":
      return slow;
    case "failed":
    case "plain":
      return true;
    case "offered":
      // Where the form is left out, a failure whose way on is the password brings it.
      return formBeside[standing.methods.password] || address.failure?.next === "password";
  }
}

interface AdminsOnlyProps {
  provider: ProviderName;
  /** The password is the way on after what just failed: it connects an account that exists. */
  connects: boolean;
}

/** Whom the password form is for, where only admins sign in with a password and it shows at all. */
function AdminsOnly({ provider, connects }: AdminsOnlyProps) {
  return (
    <p className="text-sm text-pretty text-ink-muted">
      {connects
        ? `Only admins of this server sign in with a password, but your password still does one thing: it connects the account you have to ${provider}.`
        : `Only admins of this server sign in with a password. Everyone else uses ${provider}.`}
    </p>
  );
}

/**
 * For somebody whom the provider knows under another email address than this server does. They would
 * be told to ask for an invite, and end up with a second account.
 */
function OtherAddress({ provider }: { provider: ProviderName }) {
  return (
    <p className="text-sm text-pretty text-ink-muted">
      Do you have an account here already, under another email address?{" "}
      <Link to="/login" search={{ password: true }} className={textLink}>
        Type its password
      </Link>{" "}
      to connect it to {provider}.
    </p>
  );
}

/** What stands between the provider and the password form, by whose password the server takes. */
const dividers = {
  everyone: () => <Or />,
  admins: (props) => <AdminsOnly {...props} />,
} as const satisfies Record<PasswordSignIn, (props: AdminsOnlyProps) => ReactNode>;

interface ChoicesProps extends Pick<SignInOptionsProps, "place" | "passwordForm"> {
  address: SignInAddress;
  standing: Standing;
  sso: ReturnType<typeof useStartSso>;
  purpose: StartSso;
  /** The password form is on the screen. */
  formShown: boolean;
  /** The way on is to connect the account that they have, and not to sign in through the provider. */
  connecting: boolean;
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
            {desktopApp() === null
              ? `Continuing leaves this page for ${first.name} and returns to it afterwards. `
              : `Once you have signed in to ${first.name}, this page is loaded again. `}
            What you have not saved here is lost.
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
  const { passwordForm, address, standing, sso, formShown, connecting, onAskAgain } = props;
  const name = providerNameOf(standing);
  // What has just happened here comes before what the address says.
  const stopped = sso.inBrowser.state === "stopped" ? failureWords("cancelled") : null;
  return (
    <>
      {standing.state === "asking" ? (
        <Asking formShown={formShown}>Checking how you can sign in</Asking>
      ) : (
        <FailureNotice words={stopped ?? address.failure} provider={name} />
      )}
      {connecting ? <StillConnecting provider={name} /> : <Providers {...props} />}
      <FormError>{sso.failure}</FormError>
      {standing.state === "offered" &&
        formShown &&
        !connecting &&
        dividers[standing.methods.password]({
          provider: name,
          connects: address.failure?.next === "password",
        })}
      {standing.state === "offered" && !formShown && address.failure?.next === "other_address" && (
        <OtherAddress provider={name} />
      )}
      <FormPlace shown={formShown}>{passwordForm}</FormPlace>
      {standing.state === "failed" && <AskAgain onAskAgain={onAskAgain} />}
    </>
  );
}

/**
 * The ways to sign in, on the sign-in page and in the dialog above a page: the provider first,
 * then the password form. Where only admins may use that, it is left out, unless the address of the
 * page asks for it or the dialog is above the page of an admin. On a server without a provider it is
 * the password form and nothing else.
 */
export function SignInOptions({
  place,
  proof,
  returnTo,
  forAdmin = false,
  passwordForm,
}: SignInOptionsProps) {
  const { standing, slow, askAgain } = useStanding();
  const asked = useSignInAddress(place);
  // What failed was connecting an account that they have. This stays about that account.
  const connecting = useConnecting() && place === "page" && asked.failure?.next !== "provider";
  const address = connecting ? { ...asked, password: true } : asked;
  const sso = useStartSso();
  const group = useRef<HTMLDivElement>(null);
  const [stayed, setStayed] = useState(false);

  // Once there it stays, whatever the server says later: somebody may be typing into it.
  const formShown = useEver(wantsForm({ address, forAdmin }, standing, slow));
  const purpose = { purpose: purposes[proof], return_to: returnPath(returnTo) };

  // Not `formShown`: with a provider next to it, the form shows in the same moment the server
  // answers, and that is no reason to stay.
  const formCameFirst = useEver(slow || standing.state === "failed");
  const methods = methodsOf(standing);
  const arrival = methods && {
    place,
    address,
    signedOut: signedOutHere(),
    stayed: choseToStay(),
    formCameFirst,
    inDesktopApp: desktopApp() !== null,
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
  const stopped = sso.inBrowser.state === "stopped";
  useEffect(() => {
    if (stayed || stopped) focusStill(group.current);
  }, [stayed, stopped]);

  if (automatic.going !== null) {
    const stay = () => {
      sso.stay();
      automatic.stay();
      setStayed(true);
    };
    return <OnTheWay name={automatic.going.name} onStay={stay} />;
  }
  if (sso.inBrowser.state === "waiting") return <GoOnInBrowser trip={sso.inBrowser} />;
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
        formShown={formShown}
        connecting={connecting}
        onAskAgain={askAgain}
      />
    </div>
  );
}

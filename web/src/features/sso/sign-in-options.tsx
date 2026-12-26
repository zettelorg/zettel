import { ChevronRight } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import type { PasswordSignIn, ProviderName, SignInMethods, StartSso } from "@/api/types";
import { signedOutHere } from "@/lib/signed-out";
import { Button, cx, FormError, Icon, Skeleton, Spinner, VisuallyHidden } from "@/ui";
import { textLink } from "@/lib/auth-page";

import { useSignInAddress, type Place, type SignInAddress } from "./address";
import { useAutomaticStart } from "./automatic";
import { FailureNotice } from "./failures";
import { Or, ProviderButtons } from "./parts";
import { returnPath } from "./return-path";
import { LastUserWarning } from "./signed-out-notice";
import { useEver, useReveal, useSlow } from "./use-reveal";
import { useSignInMethods, useStartSso } from "./use-sign-in-methods";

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

/** What the server has said about signing in, so far. */
interface Standing {
  /** What it last said it offers, also when asking again has failed since. */
  known: SignInMethods | null;
  /** The same, if there is a provider among it. */
  offered: SignInMethods | null;
  /** It was asked and did not say. */
  failed: boolean;
  /** It has not answered yet. */
  asking: boolean;
  /** What "the provider" is called in the sentences here. */
  name: ProviderName;
}

function standingOf(data: SignInMethods | undefined, isError: boolean): Standing {
  const known = data ?? null;
  const failed = known === null && isError;
  const offered = known !== null && known.providers.length > 0 ? known : null;
  const name = offered?.providers[0]?.name ?? "the sign-in provider";
  return { known, offered, failed, asking: known === null && !failed, name };
}

/**
 * Whether the page puts the password form on the screen. It never waits for the server for
 * long: a password must work on a day when everything else about signing in does not.
 * `slow`: the server has taken long enough that the form shows without its answer.
 */
function wantsForm(address: SignInAddress, { known, failed }: Standing, slow: boolean): boolean {
  if (address.password || slow || failed) return true;
  if (known === null) return false;
  if (known.providers.length === 0 || formBeside[known.password]) return true;
  // Where the form is folded away, a failure whose way on is the password opens it.
  return address.failure?.next === "password";
}

/** While the server is asked what it offers: the shape of what may come. */
function Asking({ formShown }: { formShown: boolean }) {
  return (
    <div aria-busy="true" className="grid gap-4">
      <VisuallyHidden>Checking how you can sign in</VisuallyHidden>
      <Skeleton shape="block" className="h-control-lg" />
      {!formShown && (
        <>
          <Skeleton shape="block" className="h-field" />
          <Skeleton shape="block" className="h-field" />
        </>
      )}
    </div>
  );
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

/**
 * Everything there is to choose from. The password form is drawn in one place whatever changes
 * around it, so that what somebody typed stays when the server answers late, or differently.
 */
function Choices(props: ChoicesProps) {
  const { place, passwordForm, address, standing, sso, purpose, form, onAskAgain } = props;
  const { offered, failed, asking, name } = standing;
  const formId = useId();
  // On the sign-in page, unless its address says that the person signed out just now: the page
  // then tells them what that leaves open. A dialog is for somebody who is still at work.
  const warns = place === "page" && !address.signedOut;
  return (
    <>
      {asking ? (
        <Asking formShown={form.shown} />
      ) : (
        <FailureNotice words={address.failure} provider={name} />
      )}
      {offered !== null && warns && (
        <LastUserWarning providers={offered.providers} verb="Continue" />
      )}
      {offered !== null && (
        <div className="grid gap-2">
          <ProviderButtons methods={offered} sso={sso} purpose={purpose} verb="Continue" />
          {place === "dialog" && (
            <p className="text-xs text-pretty text-ink-muted">
              Continuing leaves this page for {name} and returns to it afterwards. What you have not
              saved here is lost.
            </p>
          )}
        </div>
      )}
      <FormError>{sso.failure}</FormError>
      {offered !== null &&
        dividers[offered.password]({
          open: form.shown,
          controls: formId,
          provider: name,
          connects: address.failure?.next === "password",
          onToggle: form.toggle,
        })}
      <div id={formId} hidden={!form.shown} className="grid gap-4">
        {form.mounted && passwordForm}
      </div>
      {failed && (
        <p className="text-sm text-pretty text-ink-muted">
          The server could not say whether there are other ways to sign in.{" "}
          <button type="button" className={textLink} onClick={onAskAgain}>
            Ask again
          </button>
        </p>
      )}
    </>
  );
}

/**
 * The ways to sign in, on the sign-in page and in the dialog above a page: the provider first,
 * then the password form, folded away where only admins may use it. On a server without a provider
 * it is the password form and nothing else.
 */
export function SignInOptions({ place, proof, returnTo, passwordForm }: SignInOptionsProps) {
  const methods = useSignInMethods();
  const address = useSignInAddress(place);
  const sso = useStartSso();
  const group = useRef<HTMLDivElement>(null);
  const [stayed, setStayed] = useState(false);

  const standing = standingOf(methods.data, methods.isError);
  const slow = useSlow(standing.asking);
  const form = useReveal(wantsForm(address, standing, slow));
  const purpose = { purpose: purposes[proof], return_to: returnPath(returnTo) };

  // Not `form.shown`: with a provider next to it, the form shows in the same moment the server
  // answers, and that is no reason to stay.
  const formCameFirst = useEver(slow || standing.failed);
  const arrival = { place, address, signedOut: signedOutHere(), formCameFirst };
  const { known } = standing;
  const automatic = useAutomaticStart(known && { ...arrival, methods: known }, (provider) => {
    // Nobody pressed anything, so this page does not stay in the history: Back would land on a
    // page that leaves again.
    sso.start({ provider: provider.key, name: provider.name, purpose, how: "replace" });
  });

  // The button that had focus is gone. What takes its place says what the choice is now.
  useEffect(() => {
    if (stayed) group.current?.focus();
  }, [stayed]);

  if (automatic.going !== null && !sso.tried) {
    const stay = () => {
      sso.stay();
      automatic.wait();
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
        onAskAgain={() => void methods.refetch()}
      />
    </div>
  );
}

import { ChevronRight } from "lucide-react";
import { useId, useState, type ReactNode } from "react";

import type {
  PasswordSignIn,
  ProviderName,
  SignInMethods,
  SsoProvider,
  StartSso,
} from "@/api/types";
import { signedOutHere } from "@/lib/signed-out";
import { Button, cx, FormError, Icon, Spinner } from "@/ui";

import { useSignInAddress, type Place, type SignInAddress } from "./address";
import { useAutomaticStart } from "./automatic";
import { FailureNotice } from "./failures";
import { Checking, Or, ProviderButtons, textLink } from "./parts";
import { returnPath } from "./return-path";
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

interface PasswordFoldProps {
  startOpen: boolean;
  provider: ProviderName;
  children: ReactNode;
}

/** The password form where only admins may use it: out of the way, and one click from there. */
function PasswordFold({ startOpen, provider, children }: PasswordFoldProps) {
  const [open, setOpen] = useState(startOpen);
  const id = useId();
  return (
    <div className="grid gap-3">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
        className={cx(textLink, "inline-flex items-center gap-1 justify-self-start text-sm")}
      >
        <Icon
          icon={ChevronRight}
          size="sm"
          className={cx("transition-transform", open && "rotate-90")}
        />
        Sign in with a password
      </button>
      <div id={id} className="grid gap-4 empty:hidden">
        {open && (
          <>
            <p className="text-sm text-pretty text-ink-muted">
              Only admins of this server sign in with a password. Everyone else uses {provider}.
            </p>
            {children}
          </>
        )}
      </div>
    </div>
  );
}

interface PasswordPartProps extends PasswordFoldProps {
  policy: PasswordSignIn;
}

const passwordParts = {
  everyone: ({ children }) => (
    <>
      <Or />
      {children}
    </>
  ),
  admins: PasswordFold,
} as const satisfies Record<PasswordSignIn, (props: PasswordFoldProps) => ReactNode>;

function PasswordPart({ policy, ...fold }: PasswordPartProps) {
  const Part = passwordParts[policy];
  return <Part {...fold} />;
}

interface OfferedProps extends SignInOptionsProps {
  methods: SignInMethods;
  /** The first provider, whose name stands for "the provider" in the sentences here. */
  first: SsoProvider;
  address: SignInAddress;
}

/** The providers' buttons above the password form, on a server that has a provider. */
function Offered({ place, proof, returnTo, passwordForm, methods, first, address }: OfferedProps) {
  const sso = useStartSso();
  const purpose = { purpose: purposes[proof], return_to: returnPath(returnTo) };
  const arrival = { place, address, signedOut: signedOutHere(), methods };
  const automatic = useAutomaticStart(arrival, ({ key, name }) => {
    // Nobody pressed anything, so this page does not stay in the history: Back would land on a
    // page that leaves again.
    sso.start({ provider: key, name, purpose, how: "replace" });
  });

  if (automatic.going !== null && !sso.tried) {
    const stay = () => {
      sso.stay();
      automatic.wait();
    };
    return <OnTheWay name={automatic.going.name} onStay={stay} />;
  }
  return (
    <div className="grid gap-4">
      <FailureNotice words={address.failure} provider={first.name} />
      <div className="grid gap-2">
        <ProviderButtons methods={methods} sso={sso} purpose={purpose} verb="Continue" />
        {place === "dialog" && (
          <p className="text-xs text-pretty text-ink-muted">
            Continuing leaves this page for {first.name} and returns to it afterwards. What you have
            not saved here is lost.
          </p>
        )}
      </div>
      <FormError>{sso.failure}</FormError>
      <PasswordPart policy={methods.password} startOpen={address.password} provider={first.name}>
        {passwordForm}
      </PasswordPart>
    </div>
  );
}

interface UnknownProps {
  address: SignInAddress;
  passwordForm: ReactNode;
  onAskAgain: () => void;
}

/** The server did not say what it offers. A password may still work, so its form is there. */
function Unknown({ address, passwordForm, onAskAgain }: UnknownProps) {
  return (
    <div className="grid gap-4">
      <FailureNotice words={address.failure} provider="the sign-in provider" />
      {passwordForm}
      <p className="text-sm text-pretty text-ink-muted">
        The server could not say whether there are other ways to sign in.{" "}
        <button type="button" className={textLink} onClick={onAskAgain}>
          Ask again
        </button>
      </p>
    </div>
  );
}

/**
 * The ways to sign in, on the sign-in page and in the dialog above a page: the provider first,
 * then the password form, folded away where only admins may use it. On a server without a provider
 * it is the password form and nothing else.
 */
export function SignInOptions(props: SignInOptionsProps) {
  const { place, passwordForm } = props;
  const methods = useSignInMethods();
  const address = useSignInAddress(place);
  if (methods.isPending) return <Checking>Checking how you can sign in</Checking>;
  if (methods.isError) {
    const askAgain = () => void methods.refetch();
    return <Unknown address={address} passwordForm={passwordForm} onAskAgain={askAgain} />;
  }
  const [first] = methods.data.providers;
  if (first === undefined) return passwordForm;
  return <Offered {...props} methods={methods.data} first={first} address={address} />;
}

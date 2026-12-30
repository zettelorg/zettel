import { useState } from "react";

import type { OldScimSecret, ProviderName, ScimAccess, ScimSettings } from "@/api/types";
import {
  Confirm,
  FormDialog,
  LoadFailure,
  SecretDialog,
  Section,
  When,
  type Secret,
} from "@/features/settings";
import { Button, Callout, CopyField, Select, Spinner } from "@/ui";

import { Held } from "./scim-held";
import { Waiting } from "./scim-waiting";
import { useNewScimSecret, useScim, useTurnScimOff } from "./use-scim";

const people = (count: number) => (count === 1 ? "1 person" : `${count} people`);
const accounts = (count: number) => (count === 1 ? "1 account" : `${count} accounts`);

/** Whether the list is about the people who are here. If it is not, nothing happens and nobody notices. */
function Fits({ access, provider }: { access: ScimAccess; provider: ProviderName }) {
  const { people: listed, known, unlisted } = access;
  if (unlisted === 0) return null;
  if (listed > 0 && known === 0) {
    return (
      <Callout tone="danger" title="The list fits nobody who has signed in here">
        {provider} calls people something else on its list than when they sign in. So nothing that
        it says there does anything to {accounts(unlisted)} here, also when somebody is deactivated.
        Let both be the same: what the list calls externalId has to be the subject of the ID token.
      </Callout>
    );
  }
  return (
    <Callout tone="warn" title={`${accounts(unlisted)} not on the list`}>
      They have signed in through {provider}, and it does not send them, or you have said that they
      stay. So nothing that it says on its list takes anything from them. Look which people{" "}
      {provider} sends.
    </Callout>
  );
}

function Standing({ access, provider }: { access: ScimAccess; provider: ProviderName }) {
  const { people: listed, groups, last_used_at: usedAt, made_by: madeBy, made_at: madeAt } = access;
  return (
    <>
      <p>
        {listed === 0 && groups === 0
          ? `${provider} has not sent anybody yet.`
          : `${provider} has ${people(listed)} and ${groups === 1 ? "1 group" : `${groups} groups`} on its list here.`}
        {usedAt !== null && (
          <>
            {" "}
            It last sent something <When at={usedAt} form="relative" />.
          </>
        )}
      </p>
      <p className="text-sm text-ink-muted">
        {access.last_complete_at === null ? (
          `${provider} has not gone through all of its people yet, or something was missing. Whoever it does not send any more shows here only after that.`
        ) : (
          <>
            The last time that it went through all of its people and everything arrived began{" "}
            <When at={access.last_complete_at} form="relative" />.
          </>
        )}
      </p>
      <p className="text-sm text-ink-muted">
        The secret was made {madeBy !== null && <>by {madeBy} </>}on{" "}
        <When at={madeAt} form="date" />.
        {access.is_replaced &&
          ` ${provider} has not used it yet, so the one before it still works.`}
      </p>
    </>
  );
}

const keep: Record<OldScimSecret, string> = {
  until_the_new_one_is_used: "It works until the new one was used",
  ends_now: "It ends now, somebody else may have it",
};

interface NewSecretProps {
  provider: ProviderName;
  onMade: (secret: Secret) => void;
  onClose: () => void;
}

function NewSecret({ provider, onMade, onClose }: NewSecretProps) {
  const [before, setBefore] = useState<OldScimSecret>("until_the_new_one_is_used");
  const make = useNewScimSecret((secret) => {
    onMade(secret);
    onClose();
  });
  return (
    <FormDialog
      title="New secret"
      submitLabel="Make the secret"
      pending={make.isPending}
      error={make.error === null ? null : make.explain(before, make.error)}
      onSubmit={() => make.mutate(before)}
      onClose={onClose}
    >
      <p className="text-sm">Enter the new one at {provider} afterwards. Its list here stays.</p>
      <Select
        label="The secret that works now"
        value={before}
        onValueChange={setBefore}
        options={[
          { value: "until_the_new_one_is_used", label: keep.until_the_new_one_is_used },
          { value: "ends_now", label: keep.ends_now },
        ]}
      />
    </FormDialog>
  );
}

type Asked = "secret" | "off" | null;

function On({ settings, access, provider, onMade }: SettingsProps & { access: ScimAccess }) {
  const [asked, setAsked] = useState<Asked>(null);
  const off = useTurnScimOff();
  return (
    <>
      <Standing access={access} provider={provider} />
      <Held access={access} provider={provider} />
      <Fits access={access} provider={provider} />
      <Address settings={settings} provider={provider} />
      <Waiting waiting={access.waiting} count={access.waiting_count} provider={provider} />
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => setAsked("secret")}>New secret…</Button>
        <Button variant="danger" onClick={() => setAsked("off")}>
          Turn off…
        </Button>
      </div>
      {asked === "secret" && (
        <NewSecret provider={provider} onMade={onMade} onClose={() => setAsked(null)} />
      )}
      {asked === "off" && (
        <Confirm
          change={off}
          input={null}
          title="Turn it off?"
          description={`${provider} tells this server nothing by itself any more, and its list here is deleted. Accounts stay as they are. Whoever is suspended because of the list is back once ${provider} lets them sign in.`}
          confirmLabel="Turn off"
          tone="danger"
          onClose={() => setAsked(null)}
        />
      )}
    </>
  );
}

interface AddressProps {
  settings: ScimSettings;
  provider: ProviderName;
}

interface SettingsProps extends AddressProps {
  onMade: (secret: Secret) => void;
}

function Address({ settings, provider }: AddressProps) {
  return (
    <CopyField
      label="Address"
      value={settings.address}
      description={`Where ${provider} sends its list. Its SCIM provider calls it the URL.`}
    />
  );
}

function Off({ settings, provider, onMade }: SettingsProps) {
  const make = useNewScimSecret(onMade);
  return (
    <>
      <p>
        {provider} can tell this server by itself who has an account there and who is in which
        group. Then people have their account and their workspaces here before they first sign in,
        and whoever is deactivated is out at once. It is off.
      </p>
      <Callout tone="warn" title={`Everybody whom ${provider} sends gets an account`}>
        Without an invite, and also if this server gives accounts only to people who have one.
        Choose at {provider} whom it sends: those who may open this application, and nobody else.
      </Callout>
      <Callout tone="warn" title="Have people connect the accounts that they have">
        Whoever has an account here under another email address than at {provider} gets a second,
        empty one. Ask them to connect theirs first, under Account, Security. That matters most
        where only admins sign in with a password: everybody else gets in through {provider}, and so
        into the empty one.
      </Callout>
      <p>
        Turning it on makes a secret for {provider}. Whoever has it can make accounts here, suspend
        them, and say who is in the groups that rules name. docs/authentik.md says what to enter
        there.
      </p>
      <Address settings={settings} provider={provider} />
      {make.error !== null && (
        <Callout tone="danger">{make.explain("ends_now", make.error)}</Callout>
      )}
      <div>
        <Button loading={make.isPending} onClick={() => make.mutate("ends_now")}>
          Turn on
        </Button>
      </div>
    </>
  );
}

function Settings({ settings, provider }: AddressProps) {
  // Here and in neither of the two: with the first secret the one takes the place of the other.
  const [secret, setSecret] = useState<Secret | null>(null);
  const props = { settings, provider, onMade: setSecret };
  return (
    <>
      {settings.access === null ? <Off {...props} /> : <On {...props} access={settings.access} />}
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </>
  );
}

/** What the provider tells this server by itself (SCIM), beside what it is asked. */
export function Scim({ provider }: { provider: ProviderName }) {
  const scim = useScim();
  return (
    <Section title={`People from ${provider}`}>
      <div className="grid max-w-[64ch] gap-4 text-base text-pretty">
        {scim.data !== undefined ? (
          <Settings settings={scim.data} provider={provider} />
        ) : scim.error === null ? (
          <Spinner label="Loading what the provider sends" />
        ) : (
          <LoadFailure
            what="what the provider sends"
            error={scim.error}
            retrying={scim.isRefetching}
            onRetry={() => void scim.refetch()}
          />
        )}
      </div>
    </Section>
  );
}

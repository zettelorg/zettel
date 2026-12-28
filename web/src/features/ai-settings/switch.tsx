import { useId, useState } from "react";

import type { AiChoice, AiOffer, AiSettings, Space } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Confirm, LoadFailure, Section } from "@/features/settings";
import { Button, Callout, Select, Skeleton } from "@/ui";

import { useAssistantSettings, useSpaces, useSwitch } from "./use-assistant";
import { hostOf, tokens, whose } from "./words";

/** An offer and one of its models, as one line of the list to choose from. */
interface Option {
  value: string;
  label: string;
  disabled: boolean;
  offer: AiOffer;
  choice: AiChoice;
}

const keyOf = ({ connection_id: connection, model }: AiChoice) => `${connection} ${model}`;

/** Every model of every offer. One that cannot look anything up is there, and cannot be chosen. */
export function optionsOf(offers: readonly AiOffer[]): Option[] {
  return offers.flatMap((offer) =>
    offer.models.map(({ name: model, tools }) => {
      const choice = { connection_id: offer.connection_id, model };
      const isUseless = tools === "no";
      return {
        value: keyOf(choice),
        label: `${model} · ${offer.name}${isUseless ? " · cannot look things up" : ""}`,
        disabled: isUseless,
        offer,
        choice,
      };
    }),
  );
}

function Names({ title, spaces }: { title: string; spaces: readonly Space[] }) {
  const id = useId();
  if (spaces.length === 0) return null;
  return (
    <div>
      <p id={id} className="font-medium text-ink">
        {title}
      </p>
      <ul aria-labelledby={id} className="mt-1 list-disc pl-5">
        {spaces.map((space) => (
          <li key={space.id} className="wrap-anywhere">
            {space.name}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** What switching it on means, with the spaces that are open to it, before anybody says yes. */
function Meaning({ offer, spaces }: { offer: AiOffer; spaces: readonly Space[] }) {
  const { name } = useWorkspace();
  const open = spaces.filter(({ assistant }) => assistant === "open");
  const closed = spaces.filter(({ assistant }) => assistant === "closed");
  return (
    <div className="grid gap-3 text-pretty">
      <p>
        What members ask, and the pages the assistant reads for it, go to{" "}
        <strong className="font-medium text-ink">{hostOf(offer.destination)}</strong>.{" "}
        {whose(offer.destination)} Each member is asked first, and whoever does not agree sends
        nothing.
      </p>
      <div className="grid max-h-56 gap-3 overflow-y-auto rounded-md border border-line p-3 text-sm">
        <Names title="It may read these spaces" spaces={open} />
        <Names title="These stay closed" spaces={closed} />
        <p>
          {name} can have more spaces than you can open. Team spaces among them are open to the
          assistant as well, for those who can open them. Private ones stay closed until their
          owners open them.
        </p>
      </div>
    </div>
  );
}

function Standing({ option }: { option: Option }) {
  const { offer, choice } = option;
  return (
    <p className="max-w-[64ch] text-base text-pretty">
      The assistant is on and uses <strong className="font-medium">{choice.model}</strong> at{" "}
      {hostOf(offer.destination)}. {whose(offer.destination)} One person can use{" "}
      {tokens(offer.person_daily_tokens)} tokens a day, and the workspace{" "}
      {tokens(offer.workspace_daily_tokens)}.
    </p>
  );
}

type Asking = "nothing" | "on" | "off";

function Choice({ settings, spaces }: { settings: AiSettings; spaces: readonly Space[] }) {
  const { name } = useWorkspace();
  const options = optionsOf(settings.offers);
  const used = options.find(
    ({ value }) => settings.choice !== null && value === keyOf(settings.choice),
  );
  const [picked, setPicked] = useState<string | null>(null);
  const [asking, setAsking] = useState<Asking>("nothing");
  const change = useSwitch();
  const chosen = options.find(({ value }) => value === picked) ?? used;
  if (options.length === 0) {
    return (
      <Callout title="There is no language model to choose" className="max-w-[64ch]">
        The admins of this server decide which ones {name} may use. Ask one of them to connect a
        provider, under Server admin, Assistant.
      </Callout>
    );
  }
  const close = () => setAsking("nothing");
  return (
    <div className="grid gap-4">
      {used !== undefined && <Standing option={used} />}
      <Select
        label="Model"
        placeholder="Choose a model"
        className="max-w-md"
        value={chosen?.value ?? null}
        onValueChange={setPicked}
        options={options}
      />
      <div className="flex flex-wrap gap-2">
        <Button
          variant={used === undefined ? "primary" : "outline"}
          disabled={chosen === undefined || chosen === used}
          onClick={() => setAsking("on")}
        >
          {used === undefined ? "Switch on…" : "Use this model…"}
        </Button>
        {used !== undefined && <Button onClick={() => setAsking("off")}>Switch off…</Button>}
      </div>
      {asking === "on" && chosen !== undefined && (
        <Confirm
          tone="default"
          title={
            used === undefined
              ? `Switch the assistant on for ${name}?`
              : `Use ${chosen.choice.model} in ${name}?`
          }
          description={<Meaning offer={chosen.offer} spaces={spaces} />}
          confirmLabel={used === undefined ? "Switch on" : "Use this model"}
          change={change}
          input={chosen.choice}
          onClose={close}
        />
      )}
      {asking === "off" && (
        <Confirm
          tone="default"
          title={`Switch the assistant off for ${name}?`}
          description="Nothing goes to the provider from then on. Which spaces are open stays as it is, and so does what members have agreed to."
          confirmLabel="Switch off"
          change={change}
          input={null}
          onClose={close}
        />
      )}
    </div>
  );
}

/** Whether the workspace has the assistant and with which model, for its admins. */
export function SwitchSection() {
  const { name } = useWorkspace();
  const settings = useAssistantSettings();
  const spaces = useSpaces();
  const failed = settings.data === undefined ? settings : spaces;
  const isThere = settings.data !== undefined && spaces.data !== undefined;
  return (
    <Section
      title="In this workspace"
      description={`Whether ${name} has the assistant, and which language model it uses.`}
    >
      {isThere && <Choice settings={settings.data} spaces={spaces.data} />}
      {!isThere && failed.error === null && <Skeleton className="w-72" />}
      {!isThere && failed.error !== null && (
        <LoadFailure
          what="the settings of the assistant"
          error={failed.error}
          onRetry={() => void failed.refetch()}
          retrying={failed.isRefetching}
        />
      )}
    </Section>
  );
}

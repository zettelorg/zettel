import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type {
  AiConnection,
  AiKeyChange,
  AiMaker,
  AiReach,
  AiSecretKey,
  AiWorkspace,
  WorkspaceId,
} from "@/api/types";
import { FormDialog, problemIn } from "@/features/settings";
import { useFormDraft, type KeptFields } from "@/lib/form-draft";
import { SecretText } from "@/lib/secret-text";
import { Callout, Checkbox, SecretField, Select, TextField } from "@/ui";

import { presetOf, presetOrder, presets, type PresetName } from "./presets";
import { inputOf, useSaveConnection } from "./use-connections";

export interface ConnectionFormProps {
  /** `null` for a new one. */
  connection: AiConnection | null;
  secretKey: AiSecretKey;
  workspaces: readonly AiWorkspace[];
  onSaved: (connection: AiConnection) => void;
  onClose: () => void;
}

type Limits = "reach" | "person_daily_tokens" | "workspace_daily_tokens";

/** A new connection is for nobody until its admin says for whom. */
const startValues: Pick<AiConnection, Limits> = {
  person_daily_tokens: 300_000,
  workspace_daily_tokens: 3_000_000,
  reach: { to: "chosen", workspace_ids: [] },
};

/** A whole number of tokens, or `null` for anything else. Spaces and commas in it are fine. */
export function readTokens(typed: string): number | null {
  const digits = typed.replaceAll(/[\s,.]/g, "");
  const count = /^\d{1,10}$/.test(digits) ? Number(digits) : 0;
  return count >= 1 && count <= 4_294_967_295 ? count : null;
}

const formatted = (count: number) => new Intl.NumberFormat("en").format(count);

/** What the key field says below it. */
function keyHint(connection: AiConnection | null, preset: PresetName): string {
  switch (connection?.key.state) {
    case "set":
      return `Leave it empty to keep the one that ends in ${connection.key.last_four ?? "…"}. With another address it has to be entered again.`;
    case "unreadable":
      return "The server cannot read the stored one any more. Enter it again.";
    case "none":
    case undefined:
      return presets[preset].asksForKey
        ? "It is stored encrypted, and nobody sees it again."
        : "Leave it empty if none is asked for, as with Ollama. Otherwise it is stored encrypted, and nobody sees it again.";
  }
}

/** An empty field keeps the key that is there, and is no key where there is none. */
function keyChange(typed: SecretText, connection: AiConnection | null): AiKeyChange {
  const key = typed.expose().trim();
  if (key !== "") return { change: "set", key };
  return connection === null || connection.key.state === "none"
    ? { change: "none" }
    : { change: "keep" };
}

interface ReachFieldProps {
  reach: AiReach;
  workspaces: readonly AiWorkspace[];
  onChange: (reach: AiReach) => void;
}

/** What each choice means, under the field. */
const reachHints: Record<AiReach["to"], string> = {
  chosen: "Their admins then decide whether to switch the assistant on.",
  made_by_admins:
    "A workspace that somebody else made for themselves is never among them: it gets this connection only when you choose it by name. The admins of each workspace decide whether to switch the assistant on.",
};

/** Said of a workspace in the list, so that nobody gives away what they pay for without seeing it. */
const makerNotes: Record<AiMaker, string | undefined> = {
  server_admin: undefined,
  somebody_else: "Not made by a server admin",
};

function ReachField({ reach, workspaces, onChange }: ReachFieldProps) {
  const chosen = reach.to === "chosen" ? reach.workspace_ids : [];
  const toggle = (id: WorkspaceId, is: boolean) =>
    onChange({
      to: "chosen",
      workspace_ids: is ? [...chosen, id] : chosen.filter((one) => one !== id),
    });
  return (
    <div className="flex flex-col gap-3">
      <Select
        label="Which workspaces may use it"
        value={reach.to}
        onValueChange={(to) => onChange(to === "chosen" ? { to, workspace_ids: [] } : { to })}
        options={[
          { value: "chosen", label: "Only those that I choose" },
          { value: "made_by_admins", label: "All that a server admin made, also new ones" },
        ]}
        description={reachHints[reach.to]}
      />
      {reach.to === "chosen" && (
        <div role="group" aria-label="Workspaces" className="grid gap-1.5">
          {workspaces.map(({ id, name, maker }) => (
            <Checkbox
              key={id}
              label={<span className="wrap-anywhere">{name}</span>}
              description={makerNotes[maker]}
              checked={chosen.includes(id)}
              onCheckedChange={(is) => toggle(id, is)}
            />
          ))}
        </div>
      )}
    </div>
  );
}

const inputs = {
  name: "name",
  address: "address",
  key: "key",
  person_daily_tokens: "person",
  workspace_daily_tokens: "workspace",
} as const;

/** What the form begins with: what was typed before and not saved, the connection, or the first preset. */
function begin(connection: AiConnection | null, kept: KeptFields) {
  const preset: PresetName = connection === null ? "claude" : presetOf(connection);
  const { person_daily_tokens: person, workspace_daily_tokens: workspace } =
    connection ?? startValues;
  return {
    preset: kept.choice("preset", presetOrder, preset),
    name: kept.text("name", connection?.name ?? presets[preset].label),
    address: kept.text("address", connection?.address ?? presets[preset].address),
    person: kept.text("person", formatted(person)),
    workspace: kept.text("workspace", formatted(workspace)),
  };
}

/** Where a provider is, with which key, for whom, and how much of it in a day. */
export function ConnectionForm(props: ConnectionFormProps) {
  const { connection, secretKey, workspaces, onSaved, onClose } = props;
  const about = `ai-connection:${connection?.id ?? "new"}`;
  const draft = useFormDraft(about, (kept) => begin(connection, kept));
  const { fields: form, change } = draft;
  // The key is no text, so no draft takes it. For whom the connection is begins as it is now:
  // nobody gets one because of what was chosen another day.
  const [key, setKey] = useState(SecretText.none);
  const [reach, setReach] = useState(connection?.reach ?? startValues.reach);
  const save = useSaveConnection(onSaved);
  const problem = problemIn(save.error, { inputs, unknown: save.lost });
  const limits = { person: readTokens(form.person), workspace: readTokens(form.workspace) };

  const choose = (preset: PresetName) => {
    const { label, address } = presets[preset];
    // A name that somebody typed stays.
    const isTyped = presetOrder.every((one) => presets[one].label !== form.name);
    change({ preset, address, ...(!isTyped && { name: label }) });
  };
  const submit = () => {
    if (limits.person === null || limits.workspace === null) return;
    const sent = {
      id: connection?.id ?? null,
      input: {
        ...(connection === null ? { models: [] } : inputOf(connection)),
        name: form.name.trim(),
        provider: presets[form.preset].provider,
        address: form.address.trim(),
        key: keyChange(key, connection),
        reach,
        person_daily_tokens: limits.person,
        workspace_daily_tokens: limits.workspace,
      },
    };
    draft.storedBy(save.mutateAsync(sent));
  };
  const wrongNumber = (count: number | null) =>
    count === null ? "A whole number, 1 or more." : null;
  return (
    <FormDialog
      title={connection === null ? "New connection" : `Change ${connection.name}`}
      description="Only admins of this server can enter an address, because the server connects to it from inside its own network."
      submitLabel={connection === null ? "Add and check" : "Save"}
      pending={save.isPending}
      ready={
        form.name.trim() !== "" &&
        form.address.trim() !== "" &&
        limits.person !== null &&
        limits.workspace !== null
      }
      error={messageAt(problem, "form")}
      onSubmit={submit}
      onClose={onClose}
      draft={draft}
    >
      <Select
        label="Provider"
        value={form.preset}
        onValueChange={choose}
        options={presetOrder.map((value) => ({ value, label: presets[value].label }))}
      />
      <TextField
        label="Address"
        type="url"
        inputMode="url"
        value={form.address}
        onValueChange={(address) => change({ address })}
        maxLength={500}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        description={presets[form.preset].hint}
        error={messageAt(problem, "address")}
      />
      {secretKey === "missing" ? (
        <Callout title="Without a key only">
          This server cannot keep a key until ZETTEL_SECRET_KEY is set. A model on a machine of your
          own mostly asks for none.
        </Callout>
      ) : (
        <SecretField
          label="Key"
          value={key}
          onValueChange={setKey}
          maxLength={500}
          description={keyHint(connection, form.preset)}
          error={messageAt(problem, "key")}
        />
      )}
      <TextField
        label="Name"
        value={form.name}
        onValueChange={(name) => change({ name })}
        maxLength={100}
        autoComplete="off"
        description="What the admins of the workspaces see when they choose."
        error={messageAt(problem, "name")}
      />
      <ReachField reach={reach} workspaces={workspaces} onChange={setReach} />
      <div className="grid gap-4 sm:grid-cols-2">
        <TextField
          label="Tokens a day, one person"
          inputMode="numeric"
          value={form.person}
          onValueChange={(person) => change({ person })}
          error={messageAt(problem, "person") ?? wrongNumber(limits.person)}
        />
        <TextField
          label="Tokens a day, one workspace"
          inputMode="numeric"
          value={form.workspace}
          onValueChange={(workspace) => change({ workspace })}
          error={messageAt(problem, "workspace") ?? wrongNumber(limits.workspace)}
        />
      </div>
    </FormDialog>
  );
}

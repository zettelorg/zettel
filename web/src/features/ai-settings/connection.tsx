import { useState } from "react";

import type {
  AiCheck,
  AiConnection,
  AiKeyState,
  AiModel,
  AiReach,
  AiSecretKey,
  AiWorkspace,
} from "@/api/types";
import { Confirm, DataTable, Section, type Column } from "@/features/settings";
import { Badge, Button, Callout, FormError, type BadgeTone } from "@/ui";

import { CheckResult } from "./check-result";
import { ConnectionForm } from "./connection-form";
import { ModelForm } from "./model-form";
import { useCheckConnection, useDeleteConnection } from "./use-connections";
import { readsWords, tokens, toolWords } from "./words";

function keyWords(key: AiKeyState): string {
  switch (key.state) {
    case "none":
      return "None";
    case "set":
      return key.last_four === null ? "Stored" : `Stored, ends in ${key.last_four}`;
    case "unreadable":
      return "Cannot be read";
  }
}

function reachWords(reach: AiReach, workspaces: readonly AiWorkspace[]): string {
  if (reach.to === "made_by_admins") return "Every workspace that a server admin made";
  const names = workspaces.filter(({ id }) => reach.workspace_ids.includes(id));
  return names.length === 0 ? "No workspace" : names.map(({ name }) => name).join(", ");
}

function standing(check: AiCheck): { tone: BadgeTone; label: string } | null {
  if (check.state !== "done") return null;
  return check.list.result === "listed" || check.model?.result.result === "answered"
    ? { tone: "ok", label: "Answers" }
    : { tone: "danger", label: "Not working" };
}

function Fact({ label, children }: { label: string; children: string }) {
  return (
    <div className="col-span-2 grid grid-cols-subgrid">
      <dt className="font-medium text-ink">{label}</dt>
      <dd className="wrap-anywhere text-ink-muted">{children}</dd>
    </div>
  );
}

const columns: Column<AiModel>[] = [
  {
    id: "name",
    header: "Model",
    cell: ({ name }) => <span className="block truncate font-medium text-ink">{name}</span>,
  },
  { id: "tools", header: "In the notes", cell: ({ tools }) => toolWords[tools] },
  { id: "reads", header: "Reads at once", cell: readsWords, show: "wide" },
];

export interface ConnectionProps {
  connection: AiConnection;
  secretKey: AiSecretKey;
  workspaces: readonly AiWorkspace[];
}

type Asking = "nothing" | "change" | "models" | "delete";

/** One connection: where it goes, for whom, which models, and whether it works. */
export function Connection({ connection, secretKey, workspaces }: ConnectionProps) {
  const [asking, setAsking] = useState<Asking>("nothing");
  const close = () => setAsking("nothing");
  const check = useCheckConnection();
  const remove = useDeleteConnection();
  const { name, key, models } = connection;
  const isChecking = connection.check.state === "running" || check.pending(connection.id);
  const badge = standing(connection.check);
  return (
    <Section title={name}>
      <div className="grid max-w-[64ch] gap-4">
        {badge !== null && (
          <p>
            <Badge tone={badge.tone}>{badge.label}</Badge>
          </p>
        )}
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
          <Fact label="Address">{connection.address}</Fact>
          <Fact label="Key">{keyWords(key)}</Fact>
          <Fact label="For">{reachWords(connection.reach, workspaces)}</Fact>
          <Fact label="In a day">
            {`${tokens(connection.person_daily_tokens)} tokens a person, ${tokens(connection.workspace_daily_tokens)} a workspace`}
          </Fact>
        </dl>
        {key.state === "unreadable" && (
          <Callout tone="danger" title="Enter the key again">
            This server cannot open the stored key: ZETTEL_SECRET_KEY is another one than when the
            key was entered, or is not set. That is so after a backup was put back on a server with
            another secret key. Put the one from before into ZETTEL_SECRET_KEY_BEFORE and start the
            server again, or enter the key again with “Change…”. Nothing else is lost, and until
            then nothing goes to this provider.
          </Callout>
        )}
        <CheckResult check={connection.check} />
        <FormError>{check.failures.map(({ message }) => message).join(" ")}</FormError>
        {models.length === 0 ? (
          <p className="text-sm text-pretty text-ink-muted">
            No model is chosen yet, so no workspace can use this connection.
          </p>
        ) : (
          <DataTable
            caption={`Models of ${name}`}
            columns={columns}
            rows={models}
            rowKey={(model) => model.name}
            actions={(model) => (
              <Button
                size="sm"
                disabled={isChecking}
                aria-label={`Check ${model.name}`}
                onClick={() => check.mutate({ connection, model: model.name })}
              >
                Check
              </Button>
            )}
          />
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            variant={models.length === 0 ? "primary" : "outline"}
            onClick={() => setAsking("models")}
          >
            Choose models…
          </Button>
          <Button loading={isChecking} onClick={() => check.mutate({ connection, model: null })}>
            Check the connection
          </Button>
          <Button onClick={() => setAsking("change")}>Change…</Button>
          <Button onClick={() => setAsking("delete")}>Delete…</Button>
        </div>
      </div>
      {asking === "change" && (
        <ConnectionForm
          connection={connection}
          secretKey={secretKey}
          workspaces={workspaces}
          onSaved={close}
          onClose={close}
        />
      )}
      {asking === "models" && <ModelForm connection={connection} onClose={close} />}
      {asking === "delete" && (
        <Confirm
          tone="danger"
          title={`Delete the connection “${name}”?`}
          description="Its key is erased, and workspaces that use it have no assistant any more. This cannot be undone."
          confirmLabel="Delete connection"
          change={remove}
          input={connection}
          onClose={close}
        />
      )}
    </Section>
  );
}

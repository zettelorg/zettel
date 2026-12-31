import { Plus, Sparkles } from "lucide-react";
import { useState } from "react";

import type { AiConnection, AiOverview } from "@/api/types";
import { useMe } from "@/app/session";
import { AdminFrame } from "@/features/admin";
import { LoadFailure, SettingsPage } from "@/features/settings";
import { Button, Callout, EmptyState, Icon, Skeleton } from "@/ui";

import { Connection } from "./connection";
import { ConnectionForm } from "./connection-form";
import { useCheckConnection, useConnections } from "./use-connections";

/** What to do so that a key can be stored. */
function NoSecretKey() {
  return (
    <Callout
      tone="warn"
      title="This server cannot keep the key of a provider yet"
      className="mb-7 max-w-[64ch]"
    >
      <p className="mt-0.5">
        Make a secret with <code className="font-mono text-xs">openssl rand -hex 32</code>, set it
        as <code className="font-mono text-xs">ZETTEL_SECRET_KEY</code> in the server’s environment,
        and start the server again. Keys are stored encrypted with it. A provider that asks for no
        key, such as Ollama on a machine of your own, works without.
      </p>
    </Callout>
  );
}

function Connections({ overview }: { overview: AiOverview }) {
  const { connections, secret_key: secretKey, workspaces } = overview;
  return (
    <>
      {secretKey === "missing" && <NoSecretKey />}
      {connections.length === 0 ? (
        <EmptyState
          icon={Sparkles}
          title="No provider is connected"
          description="Connect one that you pay for, such as Claude, or a model on a machine of your own. Until then nothing of any workspace leaves this server for a language model."
          className="rounded-lg bg-sunken py-12"
        />
      ) : (
        connections.map((connection) => (
          <Connection
            key={connection.id}
            connection={connection}
            secretKey={secretKey}
            workspaces={workspaces}
          />
        ))
      )}
    </>
  );
}

/** The switch of the server is where all its settings are, and not on this page. */
function TurnedOff() {
  return (
    <Callout tone="warn" title="AI is turned off on this server" className="mb-7 max-w-[64ch]">
      <p className="mt-0.5">
        Nothing is sent to a language model, nobody sees the assistant, and no AI client can
        connect, because <code className="font-mono text-xs">ZETTEL_AI</code> is off. What is set up
        here is kept for when it is on again.
      </p>
    </Callout>
  );
}

function Page() {
  const { ai } = useMe();
  const overview = useConnections();
  const check = useCheckConnection();
  const [isAdding, setAdding] = useState(false);
  const added = (connection: AiConnection) => {
    setAdding(false);
    // Which models there are is the next thing to know.
    check.mutate({ connection, model: null });
  };
  return (
    <SettingsPage
      title="Assistant"
      description="Which language models this server may use, and which workspaces may choose them. Only admins of this server can enter an address or a key."
      action={
        overview.data !== undefined &&
        ai === "on" && (
          <Button
            variant="primary"
            iconStart={<Icon icon={Plus} />}
            onClick={() => setAdding(true)}
          >
            New connection
          </Button>
        )
      }
    >
      {ai === "off" && <TurnedOff />}
      {overview.data !== undefined && <Connections overview={overview.data} />}
      {overview.data === undefined && overview.error === null && (
        <div role="status" aria-label="Loading the connections" aria-busy="true">
          <Skeleton className="w-56" />
          <Skeleton className="mt-3 w-72" />
          <Skeleton className="mt-3 w-40" />
        </div>
      )}
      {overview.data === undefined && overview.error !== null && (
        <LoadFailure
          what="the connections"
          error={overview.error}
          onRetry={() => void overview.refetch()}
          retrying={overview.isRefetching}
        />
      )}
      {isAdding && overview.data !== undefined && (
        <ConnectionForm
          connection={null}
          secretKey={overview.data.secret_key}
          workspaces={overview.data.workspaces}
          onSaved={added}
          onClose={() => setAdding(false)}
        />
      )}
    </SettingsPage>
  );
}

/** The providers of language models, for the server's admins. */
export function AssistantAdminPage() {
  return (
    <AdminFrame>
      <Page />
    </AdminFrame>
  );
}

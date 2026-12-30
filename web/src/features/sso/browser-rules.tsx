import { Plus } from "lucide-react";
import { useState } from "react";

import type { ProviderName, SsoRuleStanding, StoredSsoRule } from "@/api/types";
import { DataTable, LoadFailure, RowMenu, Section, When, type Column } from "@/features/settings";
import { Badge, Button, Icon, MenuItem, Spinner } from "@/ui";

import { RuleDialog, type RuleTask } from "./rule-dialog";
import { FillRule, JoinRule } from "./rule-words";
import { useSsoRules } from "./use-sso-rules";

/** Why a rule does nothing. */
const idle: Record<SsoRuleStanding, string | null> = {
  counts: null,
  overruled: "The settings of the server have a rule for the same group and place, which counts.",
  no_workspace: "There is no workspace with this address.",
  no_group: "The workspace has no group of this name.",
};

/** What happens to somebody who leaves the group, for the rules that do not say it in their sentence. */
function Leaving({ rule }: { rule: StoredSsoRule["rule"] }) {
  if (rule.gives === "group" || rule.rule.effect === "follow" || rule.rule.group === "*") {
    return null;
  }
  return <> Leaving the group takes nothing away.</>;
}

function RuleCell({ stored, provider }: { stored: StoredSsoRule; provider: ProviderName }) {
  const { rule, standing, made_by: madeBy, made_at: madeAt } = stored;
  const why = idle[standing];
  return (
    <div className="max-w-[64ch] py-1 text-base text-pretty wrap-anywhere">
      <p>
        {rule.gives === "workspace" ? (
          <JoinRule rule={rule.rule} provider={provider} />
        ) : (
          <FillRule rule={rule.rule} provider={provider} />
        )}
        <Leaving rule={rule} />
      </p>
      {why !== null && (
        <p className="mt-1 text-sm">
          <Badge tone="warn">Does nothing</Badge> {why}
        </p>
      )}
      <p className="mt-1 text-xs text-ink-muted">
        Set {madeBy !== null && <>by {madeBy} </>}on <When at={madeAt} form="date" />
      </p>
    </div>
  );
}

/** The rule in the few words that tell it from the others, for the button beside it. */
function called({ rule: { gives, rule } }: StoredSsoRule): string {
  return gives === "group"
    ? `the rule for ${rule.group} and ${rule.fills} in ${rule.workspace}`
    : `the rule for ${rule.group} and ${rule.workspace}`;
}

interface ListProps {
  provider: ProviderName;
  onAsk: (task: RuleTask) => void;
}

function RuleList({ provider, onAsk }: ListProps) {
  const rules = useSsoRules();
  if (rules.data === undefined) {
    return rules.error === null ? (
      <Spinner label="Loading the rules" />
    ) : (
      <LoadFailure
        what="the rules"
        error={rules.error}
        retrying={rules.isRefetching}
        onRetry={() => void rules.refetch()}
      />
    );
  }
  if (rules.data.length === 0) {
    return <p className="text-base">No rule was set here.</p>;
  }
  const columns: Column<StoredSsoRule>[] = [
    {
      id: "rule",
      header: "Rule",
      cell: (stored) => <RuleCell stored={stored} provider={provider} />,
    },
  ];
  return (
    <DataTable
      caption="Rules set here"
      columns={columns}
      rows={rules.data}
      rowKey={({ id }) => id}
      actions={(rule) => (
        <RowMenu subject={called(rule)}>
          {rule.rule.gives === "workspace" && (
            <MenuItem onClick={() => onAsk({ kind: "change", rule })}>Change…</MenuItem>
          )}
          <MenuItem tone="danger" onClick={() => onAsk({ kind: "remove", rule })}>
            Remove…
          </MenuItem>
        </RowMenu>
      )}
    />
  );
}

/** The rules about groups that admins set in the browser, beside those in the settings of the server. */
export function BrowserRules({ provider }: { provider: ProviderName }) {
  const [task, setTask] = useState<RuleTask | null>(null);
  return (
    <Section
      title="Rules set here"
      description={`What people get here because of their groups at ${provider}, beside the settings above. Before a rule counts, you see whom it would give something and from whom it would take it. The audit log has a line for each rule, and for all that rules do.`}
    >
      <div className="grid gap-4">
        <RuleList provider={provider} onAsk={setTask} />
        <div>
          <Button iconStart={<Icon icon={Plus} />} onClick={() => setTask({ kind: "add" })}>
            New rule…
          </Button>
        </div>
      </div>
      {task !== null && (
        <RuleDialog task={task} provider={provider} onClose={() => setTask(null)} />
      )}
    </Section>
  );
}

import { useState } from "react";

import { parseText } from "@/api/boundary";
import { messageAt } from "@/api/form-problem";
import { onOneLine } from "@/api/single-line";
import type {
  GroupEffect,
  InviteRole,
  NewSsoRule,
  ProviderName,
  SsoRuleEdit,
  StoredSsoRule,
  WorkspaceSlug,
} from "@/api/types";
import { FormDialog, problemIn } from "@/features/settings";
import { useFormDraft, type KeptFields } from "@/lib/form-draft";
import { SECOND_PRESS_MS } from "@/lib/one-press";
import { Select, TextField } from "@/ui";

import { RulePreview } from "./rule-preview";
import { cannotBe, isNoMore, useChangeRules, usePreview, type Shown } from "./use-sso-rules";

/** What the dialog is for: a new rule, or a change of one that is there. */
export type RuleTask =
  | { kind: "add" }
  | { kind: "change"; rule: StoredSsoRule }
  | { kind: "remove"; rule: StoredSsoRule };

interface RuleDialogProps {
  task: RuleTask;
  provider: ProviderName;
  onClose: () => void;
}

/** What is entered. Each kind of rule takes a part of it. */
interface Entered {
  gives: NewSsoRule["gives"];
  group: string;
  workspace: string;
  role: InviteRole;
  effect: GroupEffect;
  make: string;
  fills: string;
}

/** What the form begins with: what was entered before and not set, or the rule as it is. */
function begin(task: RuleTask, kept: KeptFields): Entered {
  const { role, effect } =
    task.kind === "add" || task.rule.rule.gives === "group"
      ? ({ role: "member", effect: "follow" } as const)
      : task.rule.rule.rule;
  return {
    gives: kept.choice("gives", ["workspace", "group"], "workspace"),
    group: kept.text("group", ""),
    workspace: kept.text("workspace", ""),
    role: kept.choice("role", ["guest", "member", "admin"], role),
    effect: kept.choice("effect", ["follow", "add"], effect),
    make: kept.text("make", ""),
    fills: kept.text("fills", ""),
  };
}

/** By what the form is kept: a new rule, or the one that it is about. */
const aboutOf = (task: RuleTask) =>
  task.kind === "add" ? "new-sso-rule" : (`sso-rule:${task.rule.id}` as const);

function newRule(entered: Entered, workspace: WorkspaceSlug): NewSsoRule {
  const { gives, role, effect } = entered;
  const [group, make, fills] = [entered.group.trim(), entered.make.trim(), entered.fills.trim()];
  return gives === "group"
    ? { gives, group, workspace, fills }
    : { gives, group, workspace, role, effect, make: make === "" ? null : make };
}

/** `null` while what is entered cannot be an address. */
function editOf(task: RuleTask, entered: Entered): SsoRuleEdit | null {
  switch (task.kind) {
    case "add": {
      const workspace = parseText("WorkspaceSlug", entered.workspace.trim());
      return workspace === null ? null : { edit: "add", rule: newRule(entered, workspace) };
    }
    case "change": {
      const { role, effect } = entered;
      return { edit: "change", rule_id: task.rule.id, role, effect };
    }
    case "remove":
      return { edit: "remove", rule_id: task.rule.id };
  }
}

const isComplete = ({ gives, group, workspace, fills }: Entered) =>
  group.trim() !== "" && workspace.trim() !== "" && (gives === "workspace" || fills.trim() !== "");

const inputs = { slug: "make" } as const;

type Change = (changes: Partial<Entered>) => void;

const roleOptions = [
  { value: "guest", label: "Guest" },
  { value: "member", label: "Member" },
  { value: "admin", label: "Admin" },
] as const;

function RoleFields({ entered, change }: { entered: Entered; change: Change }) {
  return (
    <>
      <Select
        label="Role"
        value={entered.role}
        onValueChange={(role) => change({ role })}
        options={roleOptions}
        description="No rule makes anybody an owner."
      />
      <Select
        label="When somebody leaves the group"
        value={entered.effect}
        onValueChange={(effect) => change({ effect })}
        options={[
          { value: "follow", label: "They lose what the rule gave them" },
          { value: "add", label: "They keep it: the rule only lets people in" },
        ]}
      />
    </>
  );
}

interface NewRuleFieldsProps {
  entered: Entered;
  change: Change;
  provider: ProviderName;
  /** What is wrong with the address, and with the name of a workspace that is made. */
  problems: { workspace: string | null; make: string | null };
}

function NewRuleFields({ entered, change, provider, problems }: NewRuleFieldsProps) {
  return (
    <>
      <TextField
        label={`Group at ${provider}`}
        value={entered.group}
        // What the server refuses is taken out, as in a title: nobody can see such a character.
        onValueChange={(group) => change({ group: onOneLine(group) })}
        maxLength={500}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        description="Letter by letter as it is written there. * is everybody who signs in."
      />
      <Select
        label="Gives a place in"
        value={entered.gives}
        onValueChange={(gives) => change({ gives })}
        options={[
          { value: "workspace", label: "A workspace" },
          { value: "group", label: "A group of a workspace" },
        ]}
      />
      <TextField
        label="Address of the workspace"
        value={entered.workspace}
        onValueChange={(workspace) => change({ workspace })}
        maxLength={48}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        description="The part after /w/ in the browser."
        error={problems.workspace}
      />
      {entered.gives === "group" ? (
        <TextField
          label="Group in the workspace"
          value={entered.fills}
          onValueChange={(fills) => change({ fills })}
          maxLength={100}
          autoComplete="off"
          description="Letter by letter. From then on nobody can be put into it by hand."
        />
      ) : (
        <>
          <RoleFields entered={entered} change={change} />
          <TextField
            label="Make the workspace, with this name"
            value={entered.make}
            onValueChange={(make) => change({ make })}
            maxLength={100}
            autoComplete="off"
            description="Leave it empty if the workspace is there. Otherwise you own the new one."
            error={problems.make}
          />
        </>
      )}
    </>
  );
}

const titles = { add: "New rule", change: "Change rule", remove: "Remove rule?" } as const;
const verbs = {
  add: "Set the rule",
  change: "Change the rule",
  remove: "Remove the rule",
} as const;

/**
 * Sets a rule, changes one or removes one, in two steps: the first press shows what it does, and
 * only the second does it. Whatever is entered in between begins with the first again, so nobody
 * says yes to something that was not shown.
 */
export function RuleDialog({ task, provider, onClose }: RuleDialogProps) {
  const draft = useFormDraft(aboutOf(task), (kept) => begin(task, kept));
  const entered = draft.fields;
  const [shown, setShown] = useState<Shown | null>(null);
  const [misspelt, setMisspelt] = useState(false);
  const preview = usePreview();
  const save = useChangeRules(onClose);
  const change: Change = (changes) => {
    setShown(null);
    // An answer that is on its way is about what was entered before: `reset` drops it.
    preview.reset();
    setMisspelt(false);
    draft.change(changes);
  };
  const problem =
    problemIn(save.error, { inputs, unknown: save.lost }, isNoMore) ??
    problemIn(preview.error, { inputs, unknown: preview.lost }, cannotBe);
  const submit = () => {
    if (shown !== null) {
      // The second press of a double click is no yes to what nobody has read.
      if (Date.now() - shown.since < SECOND_PRESS_MS) return;
      draft.storedBy(save.mutateAsync(shown, { onError: () => setShown(null) }));
      return;
    }
    const edit = editOf(task, entered);
    setMisspelt(edit === null);
    save.reset();
    if (edit === null) return;
    preview.mutate(edit, {
      onSuccess: (answer) => setShown({ edit, preview: answer, since: Date.now() }),
    });
  };
  return (
    <FormDialog
      title={titles[task.kind]}
      submitLabel={shown === null ? "Show what it does" : verbs[task.kind]}
      tone={shown !== null && task.kind === "remove" ? "danger" : "default"}
      pending={preview.isPending || save.isPending}
      ready={task.kind !== "add" || isComplete(entered)}
      error={messageAt(problem, "form")}
      onSubmit={submit}
      onClose={onClose}
      draft={draft}
    >
      {task.kind === "add" && (
        <NewRuleFields
          entered={entered}
          change={change}
          provider={provider}
          problems={{
            workspace: misspelt
              ? "An address has small letters, digits and single hyphens between them."
              : null,
            make: messageAt(problem, "make"),
          }}
        />
      )}
      {task.kind === "change" && <RoleFields entered={entered} change={change} />}
      {task.kind === "remove" && (
        <p className="text-sm">
          What the rule gave stays, until somebody in the workspace takes it away. To take it away
          with the rule, empty the group at {provider} first, and wait until nobody has it any more.
        </p>
      )}
      {shown !== null && <RulePreview preview={shown.preview} />}
    </FormDialog>
  );
}

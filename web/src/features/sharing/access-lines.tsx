import { Building2, UsersRound } from "lucide-react";
import { useState, type ReactNode } from "react";

import type { AccessLevel, GrantChange, UserId } from "@/api/types";
import { Avatar, FormError, Icon, Select, Spinner, Tag } from "@/ui";

import { granteeKey, type Directory, type Who } from "./grantees";
import { levelNames } from "./levels";
import { controlOf, detailOf, shownName, whoIs, type Choice, type Line } from "./lines";
import type { Here } from "./sources";

/** How the list is changed, for somebody who may change it. */
export interface LineEditing {
  /** Whether a change to the grantee with this key is on its way. */
  pending: (row: string) => boolean;
  /** What was not done, by the key of the grantee, in whole sentences. */
  failures: ReadonlyMap<string, string>;
  onChange: (line: Line, change: GrantChange) => void;
  /** What "remove" is called: "Remove from this page". */
  removeLabel: string;
  /** A way out to offer under a refusal about this grantee. */
  wayOut?: ((row: string) => ReactNode) | undefined;
}

export interface AccessLinesProps {
  /** Names the list: "Who can open this page". */
  label: string;
  lines: readonly Line[];
  directory: Directory;
  /** What the list is the list of, for the words about where access comes from. */
  here: Here;
  me: UserId;
  /** `null` for somebody who may only read the list. */
  editing: LineEditing | null;
}

const badges: Partial<Record<Who, ReactNode>> = {
  guest: <Tag color="amber">Guest</Tag>,
  group: <Tag>Group</Tag>,
};

function Face({ who, name }: { who: Who; name: string }) {
  if (who !== "everyone" && who !== "group") return <Avatar name={name} size="md" decorative />;
  return (
    <span
      aria-hidden="true"
      className="grid size-6.5 shrink-0 place-items-center rounded-full bg-accent-soft text-accent-text"
    >
      <Icon icon={who === "group" ? UsersRound : Building2} size="sm" />
    </span>
  );
}

function toChange(choice: Choice): GrantChange {
  return choice === "remove" ? { change: "remove" } : { change: "set", level: choice };
}

interface LevelControlProps {
  line: Line;
  value: AccessLevel;
  choices: readonly Choice[];
  pending: boolean;
  editing: LineEditing;
}

/**
 * What this list gives one line, as a choice. While the change is on its way it shows what was
 * asked for and says that it is being saved, and takes no second change; it then shows what the
 * server says. It is never disabled: that would take the focus of somebody who chose by keyboard
 * out of the dialog.
 */
function LevelControl({ line, value, choices, pending, editing }: LevelControlProps) {
  const [asked, setAsked] = useState<Choice>(value);
  const name = shownName(line);
  const options = choices.map((choice) => ({
    value: choice,
    label: choice === "remove" ? editing.removeLabel : levelNames[choice],
  }));
  return (
    <span className="flex shrink-0 items-center gap-2" aria-busy={pending}>
      {pending && <Spinner size="sm" label={`Saving the change to ${name}`} />}
      <Select<Choice>
        label={`Access for ${name}`}
        hideLabel
        variant="ghost"
        value={pending ? asked : value}
        options={options}
        onValueChange={(choice) => {
          if (pending || choice === value) return;
          setAsked(choice);
          editing.onChange(line, toChange(choice));
        }}
      />
    </span>
  );
}

interface RowProps extends Omit<AccessLinesProps, "label" | "lines"> {
  line: Line;
}

interface NamedProps {
  name: string;
  who: Who;
  isMe: boolean;
  detail: string;
}

/** Who a line is about, and under the name where their access comes from. */
function Named({ name, who, isMe, detail }: NamedProps) {
  return (
    <div className="min-w-0 flex-1">
      <p className="flex min-w-0 items-center gap-1.5 text-sm font-medium text-ink">
        <bdi className="truncate" title={name}>
          {name}
        </bdi>
        {isMe && <span className="shrink-0 font-normal text-ink-muted">(you)</span>}
        {badges[who]}
      </p>
      <p className="text-xs text-pretty wrap-anywhere text-ink-muted">{detail}</p>
    </div>
  );
}

/** The choice a line offers to somebody who may change the list, or `null` when it offers none. */
function choiceOf(line: Line, who: Who, me: UserId, editing: LineEditing | null) {
  if (editing === null) return null;
  const control = controlOf(line, who, me);
  if (control.kind === "text") return null;
  const pending = editing.pending(granteeKey(line.grantee));
  return {
    value: control.value,
    element: (
      <LevelControl
        line={line}
        value={control.value}
        choices={control.choices}
        pending={pending}
        editing={editing}
      />
    ),
  };
}

function Row({ line, directory, here, me, editing }: RowProps) {
  const who = whoIs(line.grantee, directory);
  const name = shownName(line);
  const row = granteeKey(line.grantee);
  const failure = editing?.failures.get(row);
  const choice = choiceOf(line, who, me, editing);
  // The choice is about what this list gives. Where the person really has something else, that
  // is what the line says first, and the choice stands apart under it.
  const apart = choice !== null && choice.value !== line.level;
  return (
    <li className="py-1.5">
      <div className="flex min-w-0 items-center gap-2.5">
        <Face who={who} name={name} />
        <Named
          name={name}
          who={who}
          isMe={line.grantee.kind === "user" && line.grantee.user_id === me}
          detail={detailOf(line, directory, here)}
        />
        {choice === null || apart ? (
          <span className="shrink-0 px-2.5 text-sm text-ink-muted">{levelNames[line.level]}</span>
        ) : (
          choice.element
        )}
      </div>
      {apart && line.direct !== null && (
        <div className="mt-1 flex items-center justify-end gap-2 text-xs text-ink-muted">
          {line.grantee.kind === "user" ? "Given here by name:" : "Given here:"}
          {choice.element}
        </div>
      )}
      {failure !== undefined && (
        <FormError className="mt-2">
          {failure}
          {editing?.wayOut?.(row)}
        </FormError>
      )}
    </li>
  );
}

/** Everyone who has access, one line each: who, why, and how much. */
export function AccessLines({ label, lines, ...row }: AccessLinesProps) {
  return (
    <ul aria-label={label} className="flex flex-col">
      {lines.map((line) => (
        <Row key={granteeKey(line.grantee)} line={line} {...row} />
      ))}
    </ul>
  );
}

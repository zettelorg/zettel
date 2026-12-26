import { Building2, UsersRound } from "lucide-react";
import { useState, type ReactNode } from "react";

import type { AccessLevel, GrantChange, UserId } from "@/api/types";
import { Avatar, FormError, Icon, Select, Spinner, Tag } from "@/ui";

import { granteeKey, type Directory, type Who } from "./grantees";
import { levelNames } from "./levels";
import { controlOf, detailOf, shownName, whoIs, type Choice, type Line } from "./lines";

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
 * The level of one line as a choice. While the change is on its way it shows what was asked for,
 * cannot be changed again, and says that it is being saved; it then shows what the server says.
 */
function LevelControl({ line, value, choices, pending, editing }: LevelControlProps) {
  const [asked, setAsked] = useState<Choice>(value);
  const name = shownName(line);
  const options = choices.map((choice) => ({
    value: choice,
    label: choice === "remove" ? editing.removeLabel : levelNames[choice],
  }));
  return (
    <span className="flex shrink-0 items-center gap-2">
      {pending && <Spinner size="sm" label={`Saving the change to ${name}`} />}
      <Select<Choice>
        label={`Access for ${name}`}
        hideLabel
        variant="ghost"
        value={pending ? asked : value}
        options={options}
        disabled={pending}
        onValueChange={(choice) => {
          if (choice === value) return;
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

function Row({ line, directory, me, editing }: RowProps) {
  const who = whoIs(line.grantee, directory);
  const name = shownName(line);
  const row = granteeKey(line.grantee);
  const pending = editing?.pending(row) ?? false;
  const failure = editing?.failures.get(row);
  const control = editing === null ? { kind: "text" as const } : controlOf(line, who, me);
  const isMe = line.grantee.kind === "user" && line.grantee.user_id === me;
  return (
    <li className="py-1.5" aria-busy={pending}>
      <div className="flex min-w-0 items-center gap-2.5">
        <Face who={who} name={name} />
        <div className="min-w-0 flex-1">
          <p className="flex min-w-0 items-center gap-1.5 text-sm font-medium text-ink">
            <bdi className="truncate" title={name}>
              {name}
            </bdi>
            {isMe && <span className="shrink-0 font-normal text-ink-muted">(you)</span>}
            {badges[who]}
          </p>
          <p className="text-xs text-pretty wrap-anywhere text-ink-muted">
            {detailOf(line, directory)}
          </p>
        </div>
        {control.kind === "select" && editing !== null ? (
          <LevelControl
            line={line}
            value={control.value}
            choices={control.choices}
            pending={pending}
            editing={editing}
          />
        ) : (
          <span className="shrink-0 px-2.5 text-sm text-ink-muted">{levelNames[line.level]}</span>
        )}
      </div>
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

import { useState, type ReactNode } from "react";

import type { AccessLevel, AccessStanding, GrantChange, UserId } from "@/api/types";
import { Confirm } from "@/features/settings";
import { Callout } from "@/ui";

import { AccessLines, type LineEditing } from "./access-lines";
import { AddPeople } from "./add-people";
import { granteeKey, type Candidate } from "./grantees";
import { shownName, type Line } from "./lines";
import { questionFor, type Asking, type Place } from "./questions";
import type { DirectoryState } from "./queries";
import type { Granting, Grants } from "./use-grants";

export interface GrantEditorProps {
  /** Names the list: "Who can open this page". */
  label: string;
  /** What the list is the list of, for the questions about a change to it. */
  place: Place;
  lines: readonly Line[];
  people: DirectoryState;
  me: UserId;
  /** What the reader can do, and why, as the server says it with the list. */
  mine: AccessStanding;
  grants: Grants;
  /**
   * Whether the reader may change the list now. `false` also while the list is out of date: a
   * change would be made on the strength of something that may no longer be so.
   */
  editable: boolean;
  /** What taking a line off the list is called: "Remove from this page". */
  removeLabel: string;
  /** A way out to offer under a refusal about a grantee, such as a button. */
  wayOut?: (row: string) => ReactNode;
  /** Offers a guest invite for an address that belongs to nobody here. Not for a space. */
  onInviteGuest?: (email: string) => void;
  /** What stands between the field that adds people and the list. */
  children?: ReactNode;
}

/**
 * A list of who has access with the field that adds to it, for a page and for a space alike. A
 * change that is more than it looks like is asked about first: sharing with everyone, removing
 * somebody who gets in another way, and taking one's own full access away.
 */
export function GrantEditor({
  label,
  place,
  lines,
  people,
  me,
  mine,
  grants,
  editable,
  removeLabel,
  wayOut,
  onInviteGuest,
  children,
}: GrantEditorProps) {
  const [asking, setAsking] = useState<Asking | null>(null);
  // What a change left behind that the list does not show: somebody who is off it and still in.
  const [notes, setNotes] = useState<readonly string[]>([]);
  const listed = new Set(lines.map(({ grantee }) => granteeKey(grantee)));
  const taken = new Set(
    lines.filter(({ direct }) => direct !== null).map(({ grantee }) => granteeKey(grantee)),
  );

  const make = (granting: Granting) => {
    const question = questionFor(granting, { lines, mine, place });
    if (question === null) grants.change(granting);
    else setAsking(question);
  };
  const editing: LineEditing = {
    pending: grants.pending,
    failures: grants.failures,
    removeLabel,
    wayOut,
    onChange: (line: Line, change: GrantChange) =>
      make({ grant: { grantee: line.grantee, change }, name: shownName(line), as: "change" }),
  };
  const add = ({ grantee, name }: Candidate, level: AccessLevel) =>
    make({ grant: { grantee, change: { change: "set", level } }, name, as: "add" });

  return (
    <div className="flex flex-col gap-4">
      {editable && (
        <AddPeople
          people={people}
          taken={taken}
          listed={listed}
          pending={grants.pending}
          failures={grants.failures}
          onAdd={add}
          onInviteGuest={onInviteGuest}
        />
      )}
      {children}
      <AccessLines
        label={label}
        lines={lines}
        directory={people.directory}
        here={place}
        me={me}
        editing={editable ? editing : null}
      />
      {notes.map((note) => (
        <Callout key={note}>{note}</Callout>
      ))}
      {asking !== null && (
        <Confirm
          {...asking.question}
          change={{
            confirmed: async (granting: Granting) => {
              await grants.confirmed(granting);
              const { afterwards } = asking;
              if (afterwards !== null) setNotes((before) => [...new Set([...before, afterwards])]);
            },
            explain: grants.explain,
          }}
          input={asking.granting}
          onClose={() => setAsking(null)}
        />
      )}
    </div>
  );
}

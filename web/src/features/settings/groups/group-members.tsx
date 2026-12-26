import { Search } from "lucide-react";
import { useState } from "react";

import type { Group, Member } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Button, Checkbox, Dialog, DialogClose, FormError, Icon, Spinner, TextField } from "@/ui";

import { failures } from "../shared/attempts";
import { LoadFailure, type ListState } from "../shared/list";
import { failureOf } from "../shared/refusals";
import { RowTitle } from "../shared/row";
import { membershipRefusals, useGroupMembership } from "./use-groups";

const trust = "Whoever is in the group can open the pages shared with it.";

function matches({ display_name, email }: Member, filter: string): boolean {
  const wanted = filter.trim().toLocaleLowerCase();
  return `${display_name}\n${email}`.toLocaleLowerCase().includes(wanted);
}

interface PickerProps {
  group: Group;
  people: readonly Member[];
}

/** Everyone in the workspace with a checkbox each, and a field that narrows the list. */
function Picker({ group, people }: PickerProps) {
  const workspace = useWorkspace();
  const [filter, setFilter] = useState("");
  const membership = useGroupMembership(group.id);
  const shown = people.filter((person) => matches(person, filter));
  // Each change that was taken back, person by person. Whoever is in the group after that was
  // to be removed, and whoever is not was to be added.
  const undone = failures(membership.attempts).flatMap(([user_id, error]) => {
    const person = people.find((one) => one.user_id === user_id);
    return person === undefined ? [] : [{ person, error }];
  });
  return (
    <div className="flex flex-col gap-3">
      <TextField
        label="Filter people"
        hideLabel
        placeholder="Filter by name or address"
        iconStart={<Icon icon={Search} />}
        value={filter}
        onValueChange={setFilter}
        autoComplete="off"
      />
      {undone.map(({ person, error }) => (
        <FormError key={person.user_id}>
          {person.display_name} was not{" "}
          {group.member_ids.includes(person.user_id) ? "removed from" : "added to"} {group.name}.{" "}
          {failureOf(error, membershipRefusals)?.message}
        </FormError>
      ))}
      {shown.length === 0 ? (
        <p className="py-6 text-center text-sm text-ink-muted">
          Nobody in {workspace.name} matches “{filter.trim()}”.
        </p>
      ) : (
        <ul className="flex flex-col">
          {shown.map((person) => (
            <li key={person.user_id} className="border-b border-line py-2 last:border-b-0">
              <Checkbox
                className="flex w-full"
                label={person.display_name}
                description={person.email}
                checked={group.member_ids.includes(person.user_id)}
                onCheckedChange={(inGroup) =>
                  membership.mutate({ user_id: person.user_id, inGroup })
                }
              />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Readers({ group, people }: PickerProps) {
  const inGroup = people.filter(({ user_id }) => group.member_ids.includes(user_id));
  if (inGroup.length === 0) {
    return <p className="py-6 text-center text-sm text-ink-muted">Nobody is in this group yet.</p>;
  }
  return (
    <ul className="flex flex-col gap-3">
      {inGroup.map((person) => (
        <li key={person.user_id}>
          <RowTitle
            person={person.display_name}
            title={person.display_name}
            detail={person.email}
          />
        </li>
      ))}
    </ul>
  );
}

export interface GroupMembersDialogProps {
  group: Group;
  /** The request for the workspace's members. Without its answer nobody can be listed. */
  members: ListState<Member>;
  /** Whether the viewer may change who is in the group. */
  editable: boolean;
  onClose: () => void;
}

function People({ group, members, editable }: Omit<GroupMembersDialogProps, "onClose">) {
  // Not "nobody matches": the people are not known, which is something else.
  if (members.data === undefined) {
    return members.error === null ? (
      <Spinner label="Loading the members" className="mx-auto my-6" />
    ) : (
      <LoadFailure
        what="the members"
        error={members.error}
        onRetry={() => void members.refetch()}
        retrying={members.isRefetching}
      />
    );
  }
  return editable ? (
    <Picker group={group} people={members.data} />
  ) : (
    <Readers group={group} people={members.data} />
  );
}

/** Who is in a group. An admin changes it here, one checkbox at a time; a member reads it. */
export function GroupMembersDialog({ group, members, editable, onClose }: GroupMembersDialogProps) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={`Members of ${group.name}`}
      description={editable ? `${trust} A change counts at once.` : trust}
      footer={
        <DialogClose>
          <Button variant="primary">Done</Button>
        </DialogClose>
      }
    >
      <People group={group} members={members} editable={editable} />
    </Dialog>
  );
}

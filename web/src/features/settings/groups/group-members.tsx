import { Search } from "lucide-react";
import { useState } from "react";

import type { Group, Member } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Button, Checkbox, Dialog, DialogClose, Icon, Spinner, TextField } from "@/ui";

import { Failures } from "../shared/failures";
import { LoadFailure, type ListState } from "../shared/list";
import { MemberList } from "./member-list";
import { useGroupMembership } from "./use-groups";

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
  const membership = useGroupMembership(group);
  const shown = people.filter((person) => matches(person, filter));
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
      <Failures of={membership.failures} />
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
                onCheckedChange={(inGroup) => membership.mutate({ person, inGroup })}
              />
            </li>
          ))}
        </ul>
      )}
    </div>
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
  if (group.filling.by === "provider") {
    return <MemberList group={group} people={members.data} removable={editable} />;
  }
  return editable ? (
    <Picker group={group} people={members.data} />
  ) : (
    <MemberList group={group} people={members.data} removable={false} />
  );
}

function described({ filling }: Group, editable: boolean): string {
  if (filling.by === "provider") {
    const byProvider = `${trust} A rule of the sign-in provider puts people in and takes them out again, when they sign in there, or within minutes if this server asks the provider again. It never takes out whoever was put in by hand before.`;
    return editable
      ? `${byProvider} You can take anybody out at once. Whoever is still in the group at the provider comes back within minutes, or when they next sign in, so take them out there first.`
      : byProvider;
  }
  return editable ? `${trust} A change counts at once.` : trust;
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
      description={described(group, editable)}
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

import type { Group, Member } from "@/api/types";
import { Button } from "@/ui";

import { Failures } from "../shared/failures";
import { RowTitle } from "../shared/row";
import { useGroupMembership } from "./use-groups";

export interface MemberListProps {
  group: Group;
  people: readonly Member[];
  /** Whether the viewer may take somebody out. */
  removable: boolean;
}

/** An address, and in a group that the sign-in provider fills also who has put the person in. */
function detailOf({ filling }: Group, { user_id, email }: Member): string {
  if (filling.by === "people") return email;
  return filling.by_hand_ids.includes(user_id)
    ? `${email}, put in by hand before`
    : `${email}, put in by the sign-in provider`;
}

/** Who is in a group, for whoever cannot put anybody in. */
export function MemberList({ group, people, removable }: MemberListProps) {
  const membership = useGroupMembership(group);
  const inGroup = people.filter(({ user_id }) => group.member_ids.includes(user_id));
  return (
    <div className="flex flex-col gap-3">
      <Failures of={membership.failures} />
      {inGroup.length === 0 ? (
        <p className="py-6 text-center text-sm text-ink-muted">Nobody is in this group yet.</p>
      ) : (
        <ul className="flex flex-col gap-3">
          {inGroup.map((person) => (
            <li key={person.user_id} className="flex items-center gap-3">
              <span className="min-w-0 flex-1">
                <RowTitle
                  person={person.display_name}
                  title={person.display_name}
                  detail={detailOf(group, person)}
                />
              </span>
              {removable && (
                <Button
                  aria-label={`Take ${person.display_name} out of ${group.name}`}
                  onClick={() => membership.mutate({ person, inGroup: false })}
                >
                  Take out
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

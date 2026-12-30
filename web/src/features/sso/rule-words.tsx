import type { GroupEffect, GroupFill, GroupRule, InviteRole, ProviderName } from "@/api/types";

/** A name somebody chose, in a sentence of ours. */
export function Name({ children }: { children: string }) {
  return <strong className="font-semibold wrap-anywhere">{children}</strong>;
}

const asRole = {
  admin: "an admin",
  member: "a member",
  guest: "a guest",
} as const satisfies Record<InviteRole, string>;

/** `*` in the place of a group: everyone who signs in. */
const everyone = "*";

const effects = {
  add: { everyone: "", group: "" },
  follow: {
    everyone: ", and has the role of this rule from then on",
    group: ", for as long as they are in the group",
  },
} as const satisfies Record<GroupEffect, Record<"everyone" | "group", string>>;

/** What a rule for a place in a workspace means for people. */
export function JoinRule({
  rule: { group, workspace, role, effect },
  provider,
}: {
  rule: GroupRule;
  provider: ProviderName;
}) {
  const where = (
    <>
      the workspace <Name>{workspace}</Name> as {asRole[role]}
    </>
  );
  return group === everyone ? (
    <>
      Everyone who signs in through {provider} joins {where}
      {effects[effect].everyone}.
    </>
  ) : (
    <>
      Members of the group <Name>{group}</Name> join {where}
      {effects[effect].group}.
    </>
  );
}

/** The same for a place in a group of a workspace. */
export function FillRule({
  rule: { group, workspace, fills },
  provider,
}: {
  rule: GroupFill;
  provider: ProviderName;
}) {
  const where = (
    <>
      in the group <Name>{fills}</Name> of the workspace <Name>{workspace}</Name>
    </>
  );
  return group === everyone ? (
    <>
      Every member who signs in through {provider} is {where}.
    </>
  ) : (
    <>
      Members of the group <Name>{group}</Name> are {where}, if they are in the workspace.
    </>
  );
}

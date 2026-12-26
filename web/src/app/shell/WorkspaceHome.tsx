import { createLink } from "@tanstack/react-router";
import { ChevronRight, MailPlus, UserRound, Users, type LucideIcon } from "lucide-react";
import type { ComponentProps } from "react";

import type { WorkspaceRole } from "@/api/types";
import { PageHeading } from "@/lib/page-heading";
import { Icon } from "@/ui";

import { useWorkspace } from "../session";

const roles = {
  owner: "You are an owner of this workspace.",
  admin: "You are an admin of this workspace.",
  member: "You are a member of this workspace.",
  guest: "You are a guest here, and see the pages that were shared with you.",
} as const satisfies Record<WorkspaceRole, string>;

/** Who may open which of the pages below: the members are not a guest's to see. */
const mayInvite: readonly WorkspaceRole[] = ["owner", "admin"];
const maySeeMembers: readonly WorkspaceRole[] = ["owner", "admin", "member"];

interface WayAnchorProps extends ComponentProps<"a"> {
  icon: LucideIcon;
  title: string;
}

function WayAnchor({ icon, title, children, ...props }: WayAnchorProps) {
  return (
    <a
      {...props}
      className="flex items-center gap-3 rounded-md bg-sunken px-3.5 py-3 hover:bg-hover active:bg-pressed"
    >
      <span className="grid size-8 shrink-0 place-items-center rounded-sm bg-accent-soft text-accent-text">
        <Icon icon={icon} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-base font-medium text-ink">{title}</span>
        <span className="block text-sm text-pretty text-ink-muted">{children}</span>
      </span>
      <Icon icon={ChevronRight} className="text-ink-faint" />
    </a>
  );
}

const Way = createLink(WayAnchor);

/** What `/w/$slug` itself shows: where the person is, and the ways on that exist. */
export function WorkspaceHome() {
  const { name, slug, role } = useWorkspace();
  return (
    <div className="mx-auto max-w-measure px-gutter py-10 shell:py-14">
      <PageHeading title={name} className="wrap-anywhere" />
      <p className="mt-2 text-base text-ink-muted">{roles[role]}</p>
      <nav aria-label="In this workspace" className="mt-8 grid gap-2">
        {mayInvite.includes(role) && (
          <Way
            to="/w/$slug/settings/invites"
            params={{ slug }}
            icon={MailPlus}
            title="Invite people"
          >
            Make a link that lets somebody join this workspace.
          </Way>
        )}
        {maySeeMembers.includes(role) && (
          <Way to="/w/$slug/settings/members" params={{ slug }} icon={Users} title="Members">
            See who is here, and in which role.
          </Way>
        )}
        <Way to="/account/profile" icon={UserRound} title="Your account">
          Your name, your password and where you are signed in.
        </Way>
      </nav>
    </div>
  );
}

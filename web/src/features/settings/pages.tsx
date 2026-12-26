import { Outlet } from "@tanstack/react-router";

import { EmptyState } from "@/ui";

/** What every settings page sits in. */
export function SettingsLayout() {
  return <Outlet />;
}

export function GeneralPage() {
  return <EmptyState title="General" description="This page is not built yet." />;
}

export function MembersPage() {
  return <EmptyState title="Members" description="This page is not built yet." />;
}

export function GroupsPage() {
  return <EmptyState title="Groups" description="This page is not built yet." />;
}

export function InvitesPage() {
  return <EmptyState title="Invites" description="This page is not built yet." />;
}

export function TokensPage() {
  return <EmptyState title="API tokens" description="This page is not built yet." />;
}

export function AuditPageView() {
  return <EmptyState title="Audit log" description="This page is not built yet." />;
}

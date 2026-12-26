import { Outlet } from "@tanstack/react-router";

import { PageHeading } from "@/lib/page-heading";

/** What every settings page sits in. */
export function SettingsLayout() {
  return <Outlet />;
}

export function GeneralPage() {
  return <PageHeading title="General" />;
}

export function MembersPage() {
  return <PageHeading title="Members" />;
}

export function GroupsPage() {
  return <PageHeading title="Groups" />;
}

export function InvitesPage() {
  return <PageHeading title="Invites" />;
}

export function TokensPage() {
  return <PageHeading title="API tokens" />;
}

export function AuditPageView() {
  return <PageHeading title="Audit log" />;
}

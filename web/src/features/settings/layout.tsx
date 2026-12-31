import { Outlet, type LinkProps } from "@tanstack/react-router";

import type { WorkspaceRole } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";

import { leastRole, type PageName } from "./access";
import { preloadPage } from "./pages";
import { SettingsFrame } from "./shared/frame";
import { atLeast } from "./shared/roles";

interface PageEntry {
  page: PageName;
  label: string;
  to: LinkProps["to"];
}

/** A page of the settings that is built elsewhere, with the least role that may open it. */
interface OtherEntry {
  least: WorkspaceRole;
  label: string;
  to: LinkProps["to"];
}

/** Every page of a workspace's settings, in the order of the navigation. */
const pages = [
  { page: "general", label: "General", to: "/w/$slug/settings/general" },
  { page: "members", label: "Members", to: "/w/$slug/settings/members" },
  { page: "groups", label: "Groups", to: "/w/$slug/settings/groups" },
  { page: "invites", label: "Invites", to: "/w/$slug/settings/invites" },
  { page: "links", label: "Public links", to: "/w/$slug/settings/links" },
  { page: "tokens", label: "API tokens", to: "/w/$slug/settings/tokens" },
  { page: "audit", label: "Audit log", to: "/w/$slug/settings/audit" },
  { page: "search", label: "Search index", to: "/w/$slug/settings/search" },
] as const satisfies readonly PageEntry[];

/** Where the spaces and the pages nobody owns are looked after, and notes are brought in. Their code is the router's to load. */
const others = [
  { least: "guest", label: "Spaces", to: "/w/$slug/settings/spaces" },
  { least: "member", label: "Assistant", to: "/w/$slug/settings/assistant" },
  { least: "admin", label: "Pages without an owner", to: "/w/$slug/settings/orphans" },
  { least: "member", label: "Import", to: "/w/$slug/settings/import" },
] as const satisfies readonly OtherEntry[];

/** What every settings page of a workspace sits in: the pages the person's role may open. */
export function SettingsLayout() {
  const { name, slug, role } = useWorkspace();
  const { ai } = useMe();
  const items = pages
    .filter(({ page }) => atLeast(role, leastRole[page]))
    .map(({ page, label, to }) => ({
      label,
      link: { to, params: { slug } },
      onIntent: () => preloadPage(page),
    }));
  const elsewhere = others
    .filter(({ least }) => atLeast(role, least))
    // Where the server has no AI, nothing leads to it.
    .filter(({ to }) => ai === "on" || to !== "/w/$slug/settings/assistant")
    .map(({ label, to }) => ({ label, link: { to, params: { slug } } }));
  return (
    <SettingsFrame area={`${name} settings`} items={[...items, ...elsewhere]}>
      <Outlet />
    </SettingsFrame>
  );
}

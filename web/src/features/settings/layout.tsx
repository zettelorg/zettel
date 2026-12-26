import { Outlet, type LinkProps } from "@tanstack/react-router";

import { useWorkspace } from "@/app/session";

import { leastRole, type PageName } from "./access";
import { preloadPage } from "./pages";
import { SettingsFrame } from "./shared/frame";
import { atLeast } from "./shared/roles";

interface PageEntry {
  page: PageName;
  label: string;
  to: LinkProps["to"];
}

/** Every page of a workspace's settings, in the order of the navigation. */
const pages = [
  { page: "general", label: "General", to: "/w/$slug/settings/general" },
  { page: "members", label: "Members", to: "/w/$slug/settings/members" },
  { page: "groups", label: "Groups", to: "/w/$slug/settings/groups" },
  { page: "invites", label: "Invites", to: "/w/$slug/settings/invites" },
  { page: "tokens", label: "API tokens", to: "/w/$slug/settings/tokens" },
  { page: "audit", label: "Audit log", to: "/w/$slug/settings/audit" },
] as const satisfies readonly PageEntry[];

/** What every settings page of a workspace sits in: the pages the person's role may open. */
export function SettingsLayout() {
  const { name, slug, role } = useWorkspace();
  const items = pages
    .filter(({ page }) => atLeast(role, leastRole[page]))
    .map(({ page, label, to }) => ({
      label,
      link: { to, params: { slug } },
      onIntent: () => preloadPage(page),
    }));
  return (
    <SettingsFrame area={`${name} settings`} items={items}>
      <Outlet />
    </SettingsFrame>
  );
}

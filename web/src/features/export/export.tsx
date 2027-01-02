import { Download } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ComponentProps, MouseEvent } from "react";

import { exportUrl, type Exported } from "@/api/export";
import type { ExportFormat, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { fetched } from "@/lib/fetched-code";
import { cx, Icon, MenuItem, MenuSub } from "@/ui";
import { buttonBase, buttonVariants } from "@/ui/Button";

/** What a person calls each content of an export. */
const names = { markdown: "Markdown", html: "HTML" } satisfies Record<ExportFormat, string>;

/** In the order in which they are offered: what most people want comes first. */
const formats: readonly ExportFormat[] = ["markdown", "html"];

const watching = fetched(() => import("./watch"));

/** Without that code the browser says what it can. */
async function watch(workspace: WorkspaceId): Promise<void> {
  const code = await watching().catch(() => null);
  await code?.watchExports(workspace);
}

/**
 * A link that the browser saves and does not open. The server says what the file is called, so
 * `download` names nothing. Why a download breaks off, the browser cannot say: see `watch.ts`.
 */
function Saved({ children, href, onClick, ...props }: ComponentProps<"a">) {
  const { id } = useWorkspace();
  const clicked = (event: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(event);
    void watch(id);
  };
  return (
    <a {...props} href={href} download="" onClick={clicked}>
      {children}
    </a>
  );
}

/** The address of each content of an export, with what its link says. */
function useLinks(exported: Exported) {
  const { id } = useWorkspace();
  return formats.map((format) => ({
    format,
    label: `As ${names[format]}`,
    href: exportUrl(id, exported, format),
  }));
}

export interface ExportMenuProps {
  exported: Exported;
  /** For a menu whose other items have icons. */
  icon?: LucideIcon;
}

/** The entry of a menu that exports something: it opens the contents to choose from. */
export function ExportMenu({ exported, icon }: ExportMenuProps) {
  const links = useLinks(exported);
  return (
    <MenuSub label="Export" {...(icon !== undefined && { icon })}>
      {links.map(({ format, label, href }) => (
        <MenuItem key={format} render={<Saved href={href} />}>
          {label}
        </MenuItem>
      ))}
    </MenuSub>
  );
}

/** The same as buttons, for a page that has room for them. */
export function ExportLinks({ exported }: { exported: Exported }) {
  const links = useLinks(exported);
  return (
    <div className="flex flex-wrap gap-2">
      {links.map(({ format, label, href }) => (
        <Saved
          key={format}
          href={href}
          className={cx(buttonBase, buttonVariants.outline, "h-control gap-1.5 px-2.5 text-sm")}
        >
          <Icon icon={Download} />
          {label}
        </Saved>
      ))}
    </div>
  );
}

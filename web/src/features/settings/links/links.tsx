import { Link } from "@tanstack/react-router";
import { Globe } from "lucide-react";
import { useState } from "react";

import type { PublicLinksAllowed, PublicReach, WorkspacePublicLink } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { pageRef, UNTITLED } from "@/features/tree";
import { Callout, FormError, MenuItem, Switch } from "@/ui";

import { Only } from "../only";
import { Confirm } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { Failures } from "../shared/failures";
import { SettingsPage, textLink } from "../shared/frame";
import { ListSection } from "../shared/list";
import { LoadMore } from "../shared/paged";
import { RowMenu, RowTitle } from "../shared/row";
import { When } from "../shared/time";
import { calledOf, useEndLink, usePublicLinks, useSwitchLinks, type NamedLink } from "./use-links";

const reaches: Record<PublicReach, string> = {
  page_and_below: "Shows the page and the pages below it",
  page: "Shows only the page",
};

/** The page of a link: its title as the way to it, or that the reader cannot open it. */
function PageOf({ row: { page } }: { row: WorkspacePublicLink }) {
  const { slug } = useWorkspace();
  if (page.kind === "hidden_page") {
    return <span className="font-normal text-ink-muted">A page you cannot open</span>;
  }
  return (
    <Link
      to="/w/$slug/p/$pageRef"
      params={{ slug, pageRef: pageRef({ id: page.page_id, title: page.title }) }}
      className={textLink}
    >
      <bdi>{page.title === "" ? UNTITLED : page.title}</bdi>
    </Link>
  );
}

/**
 * Whether the reader can end the link of a row: the server says what they may do with its page,
 * and ending a link takes full access to it, from an admin too.
 */
const canEnd = ({ page }: WorkspacePublicLink): boolean =>
  page.kind === "page" && page.ending === "allowed";

/**
 * What the link is called among those of its page. The server tells that of no link whose page
 * the reader cannot open, so nothing is said of a name there, not even that there is none.
 */
function NameOf({ row: { page, link } }: { row: WorkspacePublicLink }) {
  if (page.kind === "hidden_page") return null;
  const { name } = link.settings;
  return <>{name === null ? "No name" : <bdi>“{name}”</bdi>} · </>;
}

const columns: Column<WorkspacePublicLink>[] = [
  {
    id: "page",
    header: "Page and link",
    cell: (row) => (
      <>
        <RowTitle
          title={<PageOf row={row} />}
          detail={
            <>
              <NameOf row={row} />
              {reaches[row.link.settings.shows]} · kept by{" "}
              <bdi>{row.link.kept_by.display_name}</bdi>
            </>
          }
        />
        {row.link.standing === "rests" && (
          <span className="block text-xs text-pretty text-ink-muted">
            It opens nothing for now: the sign-in provider has let go whoever keeps it.
          </span>
        )}
        {/* Below the detail and not in it: that is cut after two lines, and this has to be read. */}
        {!canEnd(row) && (
          <span className="block text-xs text-pretty text-ink-muted">
            Somebody with full access to the page can end this link.
          </span>
        )}
      </>
    ),
  },
  {
    id: "made",
    header: "Made",
    show: "wide",
    cell: ({ link }) => (
      <>
        <When at={link.made_at} form="date" />
        {link.made_by !== null && (
          <>
            {" "}
            by <bdi>{link.made_by.display_name}</bdi>
          </>
        )}
      </>
    ),
  },
  {
    id: "ends",
    header: "Ends",
    cell: ({ link: { settings } }) =>
      settings.ends_at === null ? (
        <span className="text-ink-muted">Never</span>
      ) : (
        <When at={settings.ends_at} form="date" />
      ),
  },
  {
    id: "opened",
    header: "Last opened",
    show: "wide",
    cell: ({ link }) =>
      link.last_opened_at === null ? (
        <span className="text-ink-muted">Never</span>
      ) : (
        <When at={link.last_opened_at} form="relative" />
      ),
  },
];

/** The link of a row, if the reader can end it. Nothing is offered that the server would refuse. */
function named(row: WorkspacePublicLink): NamedLink | null {
  if (row.page.kind === "hidden_page" || !canEnd(row)) return null;
  return { id: row.link.id, page_id: row.page.page_id, called: calledOf(row) };
}

interface AllowedProps {
  allowed: PublicLinksAllowed;
  /** How many links are listed, for the question before all of them end. */
  listed: number;
  /** Whether the server has more than are listed. */
  more: boolean;
}

/** Whether pages of the workspace may have public links at all. Turning that off ends them all. */
function Allowed({ allowed, listed, more }: AllowedProps) {
  const workspace = useWorkspace();
  const change = useSwitchLinks();
  const [asking, setAsking] = useState(false);
  if (allowed === "off_on_server") {
    return (
      <Callout className="max-w-[64ch]">
        Public links are turned off on this server. Whoever runs it can turn them on.
      </Callout>
    );
  }
  const count = more ? `the ${listed} below and those after them` : `${listed}`;
  const ends =
    listed === 0
      ? "There is no public link now."
      : `Every public link of ${workspace.name} ends at once: ${count}.`;
  return (
    <div className="max-w-[64ch]">
      <Switch
        label="Allow public links"
        description="People with full access to a page can make a link by which anybody reads that page, without an account."
        checked={allowed === "yes"}
        disabled={change.isPending}
        onCheckedChange={(on) => {
          if (on) change.mutate("on");
          else setAsking(true);
        }}
      />
      <FormError className="mt-3">
        {change.error !== null && change.explain(change.variables, change.error)}
      </FormError>
      {asking && (
        <Confirm
          tone="danger"
          title={`Turn public links off in ${workspace.name}?`}
          description={`${ends} This cannot be undone: turning public links on again brings none of them back, and a new link has a new address.`}
          confirmLabel={listed === 0 ? "Turn off" : "Turn off and end all links"}
          change={change}
          input="off"
          onClose={() => setAsking(false)}
        />
      )}
    </div>
  );
}

function Links() {
  const workspace = useWorkspace();
  const links = usePublicLinks();
  const end = useEndLink();
  const [ending, setEnding] = useState<NamedLink | null>(null);
  const rows = links.data?.links;
  const allowed = links.data?.allowed ?? null;
  return (
    <SettingsPage
      title="Public links"
      description={`The pages of ${workspace.name} that anybody can read who has the address of their link, without an account. A page can have several, each with a name. No address is shown here: somebody with full access to a page copies it in the share dialog of that page.`}
    >
      {allowed !== null && (
        <div className="mb-8">
          <Allowed allowed={allowed} listed={rows?.length ?? 0} more={links.hasNextPage} />
        </div>
      )}
      <Failures of={end.failures} />
      <ListSection
        query={{ ...links, data: rows }}
        what="the public links"
        caption={`Public links of ${workspace.name}`}
        columns={columns}
        rowKey={({ link }) => link.id}
        actions={(row) => {
          const link = named(row);
          return (
            link !== null && (
              <RowMenu subject={link.called}>
                <MenuItem tone="danger" onClick={() => setEnding(link)}>
                  End link…
                </MenuItem>
              </RowMenu>
            )
          );
        }}
        empty={{
          icon: Globe,
          title: "No public links",
          description:
            "Somebody with full access to a page makes one in the share dialog of that page.",
        }}
      />
      <LoadMore of={{ ...links, data: rows }} />
      {ending !== null && (
        <Confirm
          tone="danger"
          title={`End ${ending.called}?`}
          description="Its address stops working at once, for everybody who has it. If the page has other links, they go on working. This cannot be undone: an ended link never works again, and a new link has a new address."
          confirmLabel="End link"
          change={end}
          input={ending}
          onClose={() => setEnding(null)}
        />
      )}
    </SettingsPage>
  );
}

/** Every public link of a workspace, for its admins and owners: by whom, until when, and ending one. */
export function PublicLinksPage() {
  return (
    <Only
      page="links"
      title="Public links"
      what="its public links"
      next="Somebody with full access to a page sees the links of that page in its share dialog."
    >
      <Links />
    </Only>
  );
}

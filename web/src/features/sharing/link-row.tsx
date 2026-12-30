import type { PublicLink } from "@/api/types";
import { useMe } from "@/app/session";
import { RowMenu, When } from "@/features/settings";
import { Button, MenuItem, Tag } from "@/ui";

import { isOver } from "./end-day";
import { reachNames } from "./link-form";
import { called, type PublicLinksState } from "./use-public-links";

/** What is asked before something is done about the links of a page, or filled in for it. */
export type Asking =
  | { kind: "nothing" }
  | { kind: "new" }
  | { kind: "change" | "renew" | "end"; link: PublicLink }
  | { kind: "end_all" };

const quiet = "text-xs text-pretty text-ink-muted";

const times = (opened: number) => (opened === 1 ? "once" : `${opened} times`);

const rests =
  "The sign-in provider has let go whoever keeps it, so it opens nothing for now. It works again when they are back, or when somebody else keeps it.";

/** Until when the link works. One whose time is over says so, and that it opens nothing. */
function Ends({ link, over }: { link: PublicLink; over: boolean }) {
  const { ends_at } = link.settings;
  if (ends_at === null) return "It works until somebody ends it.";
  return (
    <>
      {over ? "It ended on" : "It ends on"} <When at={ends_at} form="date" />
      {over ? ", and opens nothing any more." : "."}
    </>
  );
}

/** Who made the link and when, and who answers for it now. */
function People({ link }: { link: PublicLink }) {
  const me = useMe();
  return (
    <p className={quiet}>
      Made
      {link.made_by !== null && (
        <>
          {" "}
          by <bdi>{link.made_by.display_name}</bdi>
        </>
      )}{" "}
      on <When at={link.made_at} form="date" />.{" "}
      {link.kept_by.user_id === me.user_id ? (
        "Kept by you."
      ) : (
        <>
          Kept by <bdi>{link.kept_by.display_name}</bdi>.
        </>
      )}
    </p>
  );
}

/** How often the link was opened and when last. One that nobody opened says so. */
function Opened({ link }: { link: PublicLink }) {
  return (
    <p className={quiet}>
      {link.last_opened_at === null ? (
        "Never opened."
      ) : (
        <>
          Opened {times(link.opened)}, the last time{" "}
          <When at={link.last_opened_at} form="relative" />.
        </>
      )}
    </p>
  );
}

/**
 * Why the address of a link cannot be copied, and what to do about it. The sentences hold on a
 * server that keeps addresses and on one that does not: a new address is shown at least once.
 */
const uncopied = {
  shown_once:
    "Its address was shown once, when the link was made, and this server has not kept it. So it cannot be copied here. Whoever has the address can go on using it. If it is lost, make a new address: the old one then stops working.",
  unreadable:
    "This server could not read the address that it keeps for this link, so it cannot be copied here. Whoever has the address can go on using it. Make a new address to have one that can be copied: the old one then stops working.",
} as const;

export interface LinkRowProps {
  link: PublicLink;
  state: Pick<PublicLinksState, "copy" | "keep" | "isUnshown">;
  onAsk: (asking: Asking) => void;
}

/**
 * One public link of a page: what it is called, what it shows, until when, who made and keeps it,
 * how often it was opened, and what can be done about it. Its address is not here: "Copy address"
 * asks the server for it.
 */
export function LinkRow({ link, state, onAsk }: LinkRowProps) {
  const me = useMe();
  const { copy, keep, isUnshown } = state;
  const { name, shows, ends_at } = link.settings;
  const over = isOver(ends_at);
  const resting = !over && link.standing === "rests";
  const why = link.address === "shown_once" ? "shown_once" : isUnshown(link) ? "unreadable" : null;
  const subject = called(link);
  const renew = () => onAsk({ kind: "renew", link });
  return (
    <li className="flex min-w-0 flex-wrap items-start gap-x-2.5 gap-y-1.5 py-2">
      <div className="flex min-w-0 flex-1 basis-56 flex-col gap-0.5">
        <p className="flex min-w-0 flex-wrap items-center gap-1.5 text-sm font-medium text-ink">
          <bdi className="min-w-0 truncate">
            {name ?? <span className="text-ink-muted">No name</span>}
          </bdi>
          {over && <Tag color="amber">Its time is over</Tag>}
          {resting && <Tag color="amber">It rests</Tag>}
        </p>
        <p className={quiet}>
          Shows {reachNames[shows]}. <Ends link={link} over={over} />
        </p>
        {resting && <p className={quiet}>{rests}</p>}
        <People link={link} />
        <Opened link={link} />
        {why !== null && <p className={quiet}>{uncopied[why]}</p>}
      </div>
      <span className="flex items-center gap-1.5">
        {why === null ? (
          <Button
            size="sm"
            aria-label={`Copy address of ${subject}`}
            loading={copy.pending(link.id)}
            onClick={() => copy.mutate(link)}
          >
            Copy address
          </Button>
        ) : (
          <Button size="sm" aria-label={`New address… for ${subject}`} onClick={renew}>
            New address…
          </Button>
        )}
        <RowMenu subject={subject} busy={keep.pending(link.id)}>
          <MenuItem onClick={() => onAsk({ kind: "change", link })}>Change…</MenuItem>
          {why === null && <MenuItem onClick={renew}>New address…</MenuItem>}
          {link.kept_by.user_id !== me.user_id && (
            <MenuItem onClick={() => keep.mutate(link)}>Keep it yourself</MenuItem>
          )}
          <MenuItem tone="danger" onClick={() => onAsk({ kind: "end", link })}>
            End link…
          </MenuItem>
        </RowMenu>
      </span>
    </li>
  );
}

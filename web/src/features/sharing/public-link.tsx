import { Globe, X } from "lucide-react";
import { useId, useState } from "react";

import { errorMessage } from "@/api/errors";
import type {
  PageId,
  PagePublicLink,
  PublicAbove,
  PublicLink,
  PublicLinksAllowed,
  PublicLinkSettings,
  PublicReach,
} from "@/api/types";
import { useMe } from "@/app/session";
import { Confirm, When, type Secret } from "@/features/settings";
import {
  Button,
  Callout,
  FormError,
  Icon,
  IconButton,
  Select,
  Skeleton,
  Switch,
  TextField,
} from "@/ui";

import { dayOf, endOf, today } from "./end-day";
import { isOutOfDate, OutOfDate } from "./out-of-date";
import { fresh, usePublicLink, type PublicLinkState } from "./use-public-link";

/** What anybody is told who can open the page: said next to the switch, and to those without one. */
export const PUBLIC_MEANS =
  "Anybody with the link can read this page. Pages below it that are restricted are not shown.";

/** Why there is no switch. Nothing of a link is left then: turning them off ended every one. */
const off: Record<Exclude<PublicLinksAllowed, "yes">, string> = {
  off_in_workspace:
    "Public links are turned off in this workspace. An admin can turn them on in the settings of the workspace.",
  off_on_server: "Public links are turned off on this server.",
};

const reaches: { value: PublicReach; label: string }[] = [
  { value: "page_and_below", label: "This page and the pages below it" },
  { value: "page", label: "Only this page" },
];

/** The whole sentence about a change that failed, or `null`. It is said where the change was made. */
function failureOf<Input>(change: {
  error: Error | null;
  variables: Input | undefined;
  explain: (input: Input, error: unknown) => string;
}): string | null {
  if (change.error === null || change.variables === undefined) return null;
  return change.explain(change.variables, change.error);
}

/** The pages above whose links show this one too. Ending a link of its own would not hide it. */
function Above({ above }: { above: readonly PublicAbove[] }) {
  const [first] = above;
  if (first === undefined) return null;
  const named =
    first.kind === "page" && first.title !== "" ? `“${first.title}”` : "a page above it";
  const more = above.length > 1 ? `, and of ${above.length - 1} more above it` : "";
  return (
    <Callout tone="warn">
      This page is public already: the link of <bdi>{named}</bdi>
      {more} shows it. A link of its own changes nothing about that, and ending one does not hide
      this page.
    </Callout>
  );
}

const times = (opened: number) => (opened === 1 ? "once" : `${opened} times`);

/** Who made the link and when, and how often it was opened. */
function Facts({ link }: { link: PublicLink }) {
  return (
    <p className="text-xs text-pretty text-ink-muted">
      Made
      {link.made_by !== null && (
        <>
          {" "}
          by <bdi>{link.made_by.display_name}</bdi>
        </>
      )}{" "}
      on <When at={link.made_at} form="date" />.{" "}
      {link.last_opened_at === null ? (
        "Nobody has opened it yet."
      ) : (
        <>
          Opened {times(link.opened)}, the last time{" "}
          <When at={link.last_opened_at} form="relative" />.
        </>
      )}
    </p>
  );
}

interface KeptProps {
  link: PublicLink;
  keep: PublicLinkState["keep"];
}

/** Who answers for the link: it ends when they lose full access to the page. */
function Kept({ link, keep }: KeptProps) {
  const me = useMe();
  const mine = link.kept_by.user_id === me.user_id;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
      <p className="min-w-0 flex-1 basis-56 text-xs text-pretty text-ink-muted">
        {mine ? (
          "Kept by you. The link ends when you lose full access to this page."
        ) : (
          <>
            Kept by <bdi>{link.kept_by.display_name}</bdi>. The link ends when they lose full access
            to this page.
          </>
        )}
      </p>
      {!mine && (
        <Button size="sm" loading={keep.isPending} onClick={() => keep.mutate(link.settings)}>
          Keep it yourself
        </Button>
      )}
    </div>
  );
}

interface EndDayProps {
  settings: PublicLinkSettings;
  change: PublicLinkState["change"];
}

/**
 * The day on which the link ends. The field shows what the server has, and what is being typed
 * only until that is sent: a day that is refused is not left in it.
 */
function EndDay({ settings, change }: EndDayProps) {
  const [draft, setDraft] = useState<string | null>(null);
  const [left, setLeft] = useState(false);
  const first = today();
  const stored = settings.ends_at === null ? "" : dayOf(settings.ends_at);
  const send = (ends_at: PublicLinkSettings["ends_at"]) => {
    change.mutate({ ...settings, ends_at }, { onSettled: () => setDraft(null) });
  };
  const typed = (day: string) => {
    setDraft(day);
    setLeft(false);
    const ends_at = endOf(day);
    if (day === "") send(null);
    // A year is typed digit by digit, and is long over until the last one.
    else if (ends_at !== null && day >= first) send(ends_at);
  };
  const over = draft !== null && draft !== "" && draft < first;
  return (
    <TextField
      type="date"
      label="Ends on"
      min={first}
      value={draft ?? stored}
      onValueChange={typed}
      onBlur={() => setLeft(true)}
      disabled={change.isPending}
      description="Without a day, the link works until somebody ends it."
      error={over && left ? "A link cannot end on a day that is over." : null}
      end={
        (draft ?? stored) !== "" && (
          <IconButton
            size="sm"
            variant="ghost"
            label="No end day"
            icon={X}
            onClick={() => typed("")}
          />
        )
      }
    />
  );
}

interface SettingsProps {
  named: string;
  link: PublicLink;
  state: PublicLinkState;
}

/** What a link shows, until when, who answers for it, and the way to a new address. */
function Settings({ named, link, state }: SettingsProps) {
  const { change, keep, renew } = state;
  const [renewing, setRenewing] = useState(false);
  // What was asked for is shown while it is on its way, and what the server says after that.
  const shown = change.isPending ? change.variables : link.settings;
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <p className="min-w-0 flex-1 basis-56 text-xs text-pretty text-ink-muted">
          The address was shown when the link was made, and cannot be shown again.
        </p>
        <Button size="sm" onClick={() => setRenewing(true)}>
          New address…
        </Button>
      </div>
      <div className="grid gap-3 shell:grid-cols-2">
        <Select
          label="Shows"
          value={shown.shows}
          onValueChange={(shows) => change.mutate({ ...link.settings, shows })}
          options={reaches}
          disabled={change.isPending}
        />
        <EndDay settings={shown} change={change} />
      </div>
      <FormError>{failureOf(change) ?? failureOf(keep)}</FormError>
      <Kept link={link} keep={keep} />
      <Facts link={link} />
      {renewing && (
        <Confirm
          tone="default"
          title={`Make a new address for the link of ${named}?`}
          description="The address you gave out before stops working at once, for everybody who has it. What the link shows and when it ends stay as they are."
          confirmLabel="Make new address"
          change={renew}
          input={null}
          onClose={() => setRenewing(false)}
        />
      )}
    </div>
  );
}

interface LinkProps {
  named: string;
  asked: PagePublicLink;
  state: PublicLinkState;
  /** Whether a change may be made now: not on the strength of what may no longer be so. */
  current: boolean;
}

/** The switch, and below it the link that is there. It shows what the server says. */
function Link({ named, asked, state, current }: LinkProps) {
  const { make, end } = state;
  const [ending, setEnding] = useState(false);
  const { link } = asked;
  return (
    <>
      <div className="flex items-start gap-2.5">
        <Icon icon={Globe} className="mt-0.5 text-ink-muted" />
        <Switch
          className="min-w-0 flex-1"
          label="Share with a public link"
          description={PUBLIC_MEANS}
          checked={link !== null}
          disabled={!current || make.isPending}
          onCheckedChange={(on) => {
            if (on) make.mutate(fresh);
            else setEnding(true);
          }}
        />
      </div>
      <FormError>{failureOf(make)}</FormError>
      {link !== null && current && <Settings named={named} link={link} state={state} />}
      {ending && (
        <Confirm
          tone="danger"
          title={`End the public link of ${named}?`}
          description="Its address stops working at once, for everybody who has it. This cannot be undone: an ended link never works again, and a new link has a new address."
          confirmLabel="End link"
          change={end}
          input={null}
          onClose={() => setEnding(false)}
        />
      )}
    </>
  );
}

interface PublicLinkSectionProps {
  page: PageId;
  /** How the page is called in a sentence: `“Plan”`, or "this untitled page". */
  named: string;
  /** Takes a new address, to show it once. */
  onShow: (secret: Secret) => void;
  /** Other pages may be public now, or no longer. */
  onReachChange: () => void;
}

/**
 * The public link of a page, for somebody with full access to it: whether anybody with its
 * address can read the page, what they see, until when, and the ways to end it.
 */
function PublicLinkSection({ page, named, onShow, onReachChange }: PublicLinkSectionProps) {
  const state = usePublicLink(page, { show: onShow, onReachChange });
  const heading = useId();
  const { data, error } = state.link;
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-3 border-t border-line pt-4">
      <h3 id={heading} className="text-xs font-semibold text-ink-muted">
        Public link
      </h3>
      <OutOfDate query={state.link} what="The public link of this page" />
      {data === undefined && error === null && <Skeleton className="w-56" />}
      {data === undefined && error !== null && (
        <FormError>Could not load the public link of this page. {errorMessage(error)}</FormError>
      )}
      {data !== undefined && (
        <>
          <Above above={data.above} />
          {data.allowed === "yes" ? (
            <Link named={named} asked={data} state={state} current={!isOutOfDate(state.link)} />
          ) : (
            <p className="text-xs text-pretty text-ink-muted">{off[data.allowed]}</p>
          )}
        </>
      )}
    </section>
  );
}

export interface PublicPartProps extends PublicLinkSectionProps {
  /** Whether the reader may change who the page is shared with, and knows how things are now. */
  mayChange: boolean;
  /** Whether a public link shows the page, as the page itself says. */
  isPublic: boolean;
}

/**
 * What the share dialog says of public links: everything, to somebody with full access. Anybody
 * else may not ask for the link, and is told only that the page is public, if it is.
 */
export function PublicPart({ mayChange, isPublic, ...section }: PublicPartProps) {
  if (mayChange) return <PublicLinkSection {...section} />;
  if (!isPublic) return null;
  return (
    <Callout>
      This page is public. {PUBLIC_MEANS} Only people with full access can end that.
    </Callout>
  );
}

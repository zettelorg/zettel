import { Globe } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { useId, useRef, useState, type RefObject } from "react";

import { errorMessage } from "@/api/errors";
import { limits } from "@/api/limits";
import type { PageId, PublicAbove, PublicLink, PublicLinksAllowed } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Confirm, Failures, type Confirmable, type Secret } from "@/features/settings";
import { Button, Callout, FormError, Icon, Skeleton } from "@/ui";

import { LinkForm } from "./link-form";
import { LinkRow, type Asking } from "./link-row";
import { isOutOfDate, OutOfDate } from "./out-of-date";
import { pageQuery } from "./queries";
import {
  called,
  fresh,
  linkRefusals,
  newLinkRefusals,
  usePublicLinks,
  type PublicLinksState,
} from "./use-public-links";

/** What anybody is told who can open the page: said above the list, and to those without one. */
export const PUBLIC_MEANS =
  "Anybody with the link can read this page. Pages below it that are restricted are not shown.";

/** Why there is no list. Nothing of a link is left then: turning them off ended every one. */
const off: Record<Exclude<PublicLinksAllowed, "yes">, string> = {
  off_in_workspace:
    "Public links are turned off in this workspace. An admin can turn them on in the settings of the workspace.",
  off_on_server: "Public links are turned off on this server.",
};

const FULL = `A page has at most ${limits.public_links_per_page} public links. End one that is not needed any more to make a new one.`;

const nothing: Asking = { kind: "nothing" };

/** The pages above whose links show this one too. Ending a link of its own would not hide it. */
function Above({ above }: { above: readonly PublicAbove[] }) {
  const [first] = above;
  if (first === undefined) return null;
  const named =
    first.kind === "page" && first.title !== "" ? `“${first.title}”` : "a page above it";
  const more = above.length > 1 ? `, and of ${above.length - 1} more above it` : "";
  return (
    <Callout tone="warn">
      This page is public already: a link of <bdi>{named}</bdi>
      {more} shows it. A link of its own changes nothing about that, and ending one does not hide
      this page.
    </Callout>
  );
}

/**
 * A change that ends links, for the question before it. The row of a link that has ended goes with
 * the menu that asked, so the focus cannot go back there: it goes to `home`, which is always in
 * the list. After "Cancel" it goes back to where it was.
 */
function useEnding<Input>(change: Confirmable<Input>, home: RefObject<HTMLElement | null>) {
  const ended = useRef(false);
  return {
    change: {
      explain: change.explain,
      confirmed: async (input: Input) => {
        const answer = await change.confirmed(input);
        ended.current = true;
        return answer;
      },
    },
    finalFocus: () => {
      const was = ended.current;
      ended.current = false;
      return was ? home.current : true;
    },
  };
}

interface QuestionsProps {
  page: PageId;
  named: string;
  links: readonly PublicLink[];
  asking: Asking;
  state: PublicLinksState;
  /** What gets the focus when the row that had it is gone. */
  home: RefObject<HTMLElement | null>;
  onClose: () => void;
}

/** The form and the questions of the list, one at a time. */
function Questions({ page, named, links, asking, state, home, onClose }: QuestionsProps) {
  const { make, change, renew } = state;
  const end = useEnding(state.end, home);
  const endAll = useEnding(state.endAll, home);
  switch (asking.kind) {
    case "nothing":
      return null;
    case "new":
      return (
        <LinkForm
          about={`new-link:${page}`}
          title="New public link"
          description={`Makes an address by which anybody can read ${named}, without an account. Nothing is sent: copy the address and give it to whoever should read the page.`}
          submitLabel="Make link"
          settings={fresh}
          change={make}
          known={newLinkRefusals}
          unknown="We don't know if the link was made. Look at the list before you try again."
          onSubmit={(settings) => make.mutateAsync(settings)}
          onClose={onClose}
        />
      );
    case "change":
      return (
        <LinkForm
          about={`link:${asking.link.id}`}
          title={`Change ${called(asking.link)}`}
          description="Its address stays as it is. From now on you keep the link: it ends when you lose full access to this page."
          submitLabel="Save"
          settings={asking.link.settings}
          change={change}
          known={linkRefusals}
          unknown="We don't know if the link was changed. Look at the list before you try again."
          onSubmit={(settings) =>
            change.mutateAsync({ link: asking.link, settings }, { onSuccess: onClose })
          }
          onClose={onClose}
        />
      );
    case "renew":
      return (
        <Confirm
          tone="default"
          title={`Make a new address for ${called(asking.link)}?`}
          description="The address you gave out before stops working at once, for everybody who has it. What the link shows and when it ends stay as they are, and from now on you keep it."
          confirmLabel="Make new address"
          change={renew}
          input={asking.link}
          onClose={onClose}
        />
      );
    case "end":
      return (
        <Confirm
          tone="danger"
          title={`End ${called(asking.link)} of ${named}?`}
          description={`Its address stops working at once, for everybody who has it. This cannot be undone: an ended link never works again, and a new link has a new address.${links.length > 1 ? " The other links of this page go on working." : ""}`}
          confirmLabel="End link"
          change={end.change}
          finalFocus={end.finalFocus}
          input={asking.link}
          onClose={onClose}
        />
      );
    case "end_all":
      return (
        <Confirm
          tone="danger"
          title={`End all ${links.length} public links of ${named}?`}
          description="Their addresses stop working at once, for everybody who has one. This cannot be undone: an ended link never works again, and a new link has a new address."
          confirmLabel="End all links"
          change={endAll.change}
          finalFocus={endAll.finalFocus}
          input={null}
          onClose={onClose}
        />
      );
  }
}

interface ListProps {
  page: PageId;
  /** The id of the heading that names the list. */
  heading: string;
  named: string;
  links: readonly PublicLink[];
  state: PublicLinksState;
  /** Whether a change may be made now: not on the strength of what may no longer be so. */
  current: boolean;
  asking: Asking;
  onAsk: (asking: Asking) => void;
}

/** The way to a new link, the links that are there, and what is asked about them. */
function List({ page, heading, named, links, state, current, asking, onAsk }: ListProps) {
  const full = links.length >= limits.public_links_per_page;
  const newLink = useRef<HTMLButtonElement>(null);
  return (
    <>
      <div className="flex flex-wrap items-start gap-x-2.5 gap-y-2">
        <Icon icon={Globe} className="mt-0.5 text-ink-muted" />
        <p className="min-w-0 flex-1 basis-56 text-xs text-pretty text-ink-muted">
          {PUBLIC_MEANS}
          {links.length === 0 && " This page has no link of its own."}
          {full && ` ${FULL}`}
        </p>
        <Button
          ref={newLink}
          size="sm"
          disabled={!current || full}
          onClick={() => onAsk({ kind: "new" })}
        >
          New link…
        </Button>
      </div>
      <Failures of={[...state.copy.failures, ...state.keep.failures]} />
      {current && links.length > 0 && (
        <>
          <ul aria-labelledby={heading} className="flex flex-col divide-y divide-line">
            {links.map((link) => (
              <LinkRow key={link.id} link={link} state={state} onAsk={onAsk} />
            ))}
          </ul>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
            <p className="min-w-0 flex-1 basis-56 text-xs text-pretty text-ink-muted">
              A link ends for good when whoever keeps it loses full access to this page.
            </p>
            {links.length > 1 && (
              <Button size="sm" onClick={() => onAsk({ kind: "end_all" })}>
                End all links…
              </Button>
            )}
          </div>
        </>
      )}
      {/* Not taken away while the list is out of date: a form would lose what was typed, and a
          question whose answer is on its way would never close, and be asked again later. */}
      <Questions
        page={page}
        named={named}
        links={links}
        asking={asking}
        state={state}
        home={newLink}
        onClose={() => onAsk(nothing)}
      />
    </>
  );
}

interface PublicLinksSectionProps {
  page: PageId;
  /** How the page is called in a sentence: `“Plan”`, or "this untitled page". */
  named: string;
  /** Takes an address, to show it. */
  onShow: (secret: Secret) => void;
}

/**
 * The public links of a page, for somebody with full access to it: a list of them, the newest
 * first, with what each shows, until when, and how often it was opened, and the ways to make one,
 * to copy its address, to give it a new one and to end it. It shows what the server says.
 */
function PublicLinksSection({ page, named, onShow }: PublicLinksSectionProps) {
  const [asking, setAsking] = useState<Asking>(nothing);
  const state = usePublicLinks(page, {
    show: (secret) => {
      // The form of a new link has done its work once there is an address to show.
      setAsking((was) => (was.kind === "new" ? nothing : was));
      onShow(secret);
    },
  });
  const heading = useId();
  const { id: workspace } = useWorkspace();
  const isDatabase = useQuery(pageQuery(workspace, page)).data?.kind === "database";
  const { data, error } = state.links;
  const ask = (next: Asking) => {
    // A failure of the last time is not the next form's.
    state.make.reset();
    state.change.reset();
    setAsking(next);
  };
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-3 border-t border-line pt-4">
      <h3 id={heading} className="text-xs font-semibold text-ink-muted">
        Public links
      </h3>
      <OutOfDate query={state.links} what="The public links of this page" />
      {data === undefined && error === null && <Skeleton className="w-56" />}
      {data === undefined && error !== null && (
        <FormError>Could not load the public links of this page. {errorMessage(error)}</FormError>
      )}
      {data !== undefined && <Above above={data.above} />}
      {data !== undefined && data.allowed !== "yes" && (
        <p className="text-xs text-pretty text-ink-muted">{off[data.allowed]}</p>
      )}
      {data?.allowed === "yes" && isDatabase && (
        <p className="text-xs text-pretty text-ink-muted">
          Visitors see the text of this database and, if a link shows the pages inside too, its rows
          as a list of pages. They see no columns and no values.
        </p>
      )}
      {data?.allowed === "yes" && (
        <List
          page={page}
          heading={heading}
          named={named}
          links={data.items}
          state={state}
          current={!isOutOfDate(state.links)}
          asking={asking}
          onAsk={ask}
        />
      )}
    </section>
  );
}

export interface PublicPartProps extends PublicLinksSectionProps {
  /** Whether the reader may change who the page is shared with, and knows how things are now. */
  mayChange: boolean;
  /** Whether a public link shows the page, as the page itself says. */
  isPublic: boolean;
}

/**
 * What the share dialog says of public links: everything, to somebody with full access. Anybody
 * else may not ask for the links, and is told only that the page is public, if it is.
 */
export function PublicPart({ mayChange, isPublic, ...section }: PublicPartProps) {
  if (mayChange) return <PublicLinksSection {...section} />;
  if (!isPublic) return null;
  return (
    <Callout>
      This page is public. {PUBLIC_MEANS} Only people with full access can end that.
    </Callout>
  );
}

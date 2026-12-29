import { useQuery } from "@tanstack/react-query";

import { errorCode, errorMessage } from "@/api/errors";
import { unknownOutcome } from "@/api/outcome";
import { pageQuery, publicLinksQuery } from "@/api/page";
import type { PageId, PagePublicLinks } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { AlertDialog } from "@/ui";

interface Words {
  verb: string;
  failed: string;
  /** What anybody can read then, after "will be able to read". */
  reads: (named: string) => string;
}

const withBelow = (named: string) =>
  `${named} and the pages below it, without an account. Pages below it that are restricted are not shown.`;

/** What brings pages to where a public link shows them, and what is said when that failed. */
const words = {
  move: { verb: "Move", failed: "The page was not moved.", reads: withBelow },
  move_several: {
    verb: "Move",
    failed: "Not every page was moved.",
    reads: (named) =>
      `${named} and the pages below them, without an account. Pages below them that are restricted are not shown.`,
  },
  restore: { verb: "Restore", failed: "The page was not restored.", reads: withBelow },
  inherit: {
    verb: "Stop restricting",
    failed: "The page is still restricted.",
    reads: withBelow,
  },
  import: {
    verb: "Import",
    failed: "The import was not started.",
    reads: (named) => `${named}, without an account.`,
  },
} as const satisfies Record<string, Words>;

/** The page with the link, where its name is not for the reader to know, or could not be had. */
const SOME_PAGE = "a page above it";

/**
 * Where pages come to, as far as that is known here: the question names the page whose link
 * shows them there.
 */
export type PublicPlace =
  /** Below this page. */
  | { at: "below"; page: PageId }
  /** Back to where this page was before it went to the trash, which its own answer says. */
  | { at: "old_place"; of: PageId }
  /** Not below a page, or somewhere that nobody here can name. */
  | { at: "unknown" };

/** Below `page`, or nowhere that is known if there is none. */
export const belowPage = (page: PageId | null): PublicPlace =>
  page === null ? { at: "unknown" } : { at: "below", page };

/** Whether the server asks for the person's consent to a page becoming public, and did nothing. */
export const asksToPublish = (error: unknown): boolean => errorCode(error) === "would_be_public";

/**
 * For the dialog of another question whose yes may bring this one: that is the next question,
 * and nothing that the dialog has to say as a failure.
 */
export const unlessAskedToPublish = (sending: Promise<unknown>): Promise<unknown> =>
  sending.catch((error: unknown) => {
    if (!asksToPublish(error)) throw error;
  });

/**
 * Whether the link of a place itself shows what is put below it. One for the page alone does
 * not: then it is a link further up that does, though the place has one too.
 */
const showsBelow = (asked: PagePublicLinks | undefined): boolean =>
  asked?.links.some(({ settings }) => settings.shows === "page_and_below") === true;

/**
 * The page whose link will show what comes below a page, as it reads in a sentence: `“Plan”`.
 * `asked` is what the server says of the links of that page, and `own` its title. It is the page
 * itself if its link shows what is below it, or else the nearest page above it whose link does:
 * the server lists only such links above, the nearest first. Whoever may not ask about the links
 * of that place is told no name, and neither is anybody about a page they cannot open.
 */
export function linkedFrom(asked: PagePublicLinks | undefined, own: string | undefined): string {
  if (asked === undefined) return SOME_PAGE;
  const [above] = asked.above;
  const title = showsBelow(asked) ? own : above?.kind === "page" ? above.title : undefined;
  return title === undefined || title === "" ? SOME_PAGE : `“${title}”`;
}

/** Neither question is the reason for the dialog: a failure only leaves the name out. */
const quiet = { meta: { handles: "all" } } as const;

/**
 * Asked when the question arises, whatever was kept from before: that may be older than the
 * link. And not again while the question stands, so that its words do not change under the
 * reader.
 */
const now = {
  refetchOnMount: "always",
  refetchOnWindowFocus: false,
  refetchOnReconnect: false,
} as const;

interface QuestionProps {
  /** What brings the pages there. */
  action: keyof typeof words;
  /**
   * What becomes public, as the question names it: `“Notes”`, "this untitled page", "the
   * imported pages".
   */
  named: string;
  /** Sends the change with the person's consent. The dialog closes when it succeeded. */
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
}

function Question({ action, named, from, onConfirm, onClose }: QuestionProps & { from: string }) {
  const { verb, failed, reads } = words[action];
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      tone="danger"
      title={<span className="wrap-anywhere">Make {named} public?</span>}
      description={
        <>
          Anybody with the link of <bdi>{from}</bdi> will be able to read {reads(named)}
        </>
      }
      confirmLabel={`${verb} and make public`}
      onConfirm={onConfirm}
      // An answer that never came is not a refusal: the pages may be public by now.
      failureMessage={(error) => unknownOutcome(error) ?? `${failed} ${errorMessage(error)}`}
    />
  );
}

/**
 * The question with the name of the page whose link it is about, as far as the reader may know.
 * It is not put before the server has said which page that is, or that it will not say: a
 * question that names one page and then another is read wrongly. Every request has a time limit,
 * so the wait has one too.
 */
function Below({ below, ...question }: QuestionProps & { below: PageId }) {
  const { id } = useWorkspace();
  const link = useQuery({ ...publicLinksQuery(id, below), ...quiet, ...now });
  const asked = link.isError ? undefined : link.data;
  // The title of that page is needed only if the link that shows what is below it is its own.
  const isOwn = link.isFetchedAfterMount && showsBelow(asked);
  const own = useQuery({ ...pageQuery(id, below), ...quiet, enabled: isOwn });
  if (!link.isFetchedAfterMount || (isOwn && own.isPending)) return null;
  return <Question {...question} from={linkedFrom(asked, own.data?.node.title)} />;
}

/** The same for a page in the trash: it comes back below the page that it was below. */
function Back({ of, ...question }: QuestionProps & { of: PageId }) {
  const { id } = useWorkspace();
  const trashed = useQuery({ ...pageQuery(id, of), ...quiet });
  if (trashed.isPending) return null;
  const placement = trashed.data?.node.placement;
  if (placement?.at !== "child") return <Question {...question} from={SOME_PAGE} />;
  return <Below {...question} below={placement.parent_id} />;
}

export interface PublicConfirmProps extends QuestionProps {
  /** Where they are put. */
  place: PublicPlace;
}

/**
 * The question before pages come to where a public link shows them: the server refused with
 * `would_be_public` and changed nothing, and only a person can say that anybody may read them
 * from then on. It names the page whose link that is, for somebody who may know it.
 */
export function PublicConfirm({ place, ...question }: PublicConfirmProps) {
  switch (place.at) {
    case "unknown":
      return <Question {...question} from={SOME_PAGE} />;
    case "below":
      return <Below {...question} below={place.page} />;
    case "old_place":
      return <Back {...question} of={place.of} />;
  }
}

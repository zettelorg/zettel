import { useQuery } from "@tanstack/react-query";

import { errorCode, errorMessage } from "@/api/errors";
import { unknownOutcome } from "@/api/outcome";
import { pageQuery, publicLinkQuery } from "@/api/page";
import type { PageId, PagePublicLink } from "@/api/types";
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

/** The page with the link, where its name is not known to the reader, or not yet. */
const SOME_PAGE = "a page above it";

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
 * The page whose link will show what comes below a page, as it reads in a sentence: `“Plan”`.
 * `asked` is what the server says of the links of that page, and `own` its title. It is the page
 * itself if it has a link, or else a page above it. Whoever may not ask about the links of that
 * place is told no name, and neither is anybody about a page they cannot open.
 */
export function linkedFrom(asked: PagePublicLink | undefined, own: string | undefined): string {
  if (asked === undefined) return SOME_PAGE;
  const [above] = asked.above;
  const title = asked.link !== null ? own : above?.kind === "page" ? above.title : undefined;
  return title === undefined || title === "" ? SOME_PAGE : `“${title}”`;
}

/** Neither question is the reason for the dialog: a failure only leaves the name out. */
const quiet = { meta: { handles: "all" } } as const;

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

/** The question with the name of the page whose link it is about, as far as the reader may know. */
function Below({ below, ...question }: QuestionProps & { below: PageId }) {
  const { id } = useWorkspace();
  const link = useQuery({ ...publicLinkQuery(id, below), ...quiet });
  // The title of that page is needed only if the link is its own.
  const own = useQuery({ ...pageQuery(id, below), ...quiet, enabled: link.data?.link != null });
  return <Question {...question} from={linkedFrom(link.data, own.data?.node.title)} />;
}

export interface PublicConfirmProps extends QuestionProps {
  /** The page that they are put below, or `null` where the place is not known here. */
  below: PageId | null;
}

/**
 * The question before pages come to where a public link shows them: the server refused with
 * `would_be_public` and changed nothing, and only a person can say that anybody may read them
 * from then on. It names the page whose link that is, for somebody who may know it.
 */
export function PublicConfirm({ below, ...question }: PublicConfirmProps) {
  if (below === null) return <Question {...question} from={SOME_PAGE} />;
  return <Below {...question} below={below} />;
}

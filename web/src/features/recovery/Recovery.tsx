import { useEffect, useRef, useState, type ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type { AccessLevel, PageVersion, LastGoodBody, PageId } from "@/api/types";
import type { UnsentText } from "@/editor";
import { formatMoment } from "@/features/settings";
import { atLeastLevel } from "@/features/sharing";
import { useTree } from "@/features/tree";
import { copyOutcome, copyText } from "@/lib/clipboard";
import { reload } from "@/lib/leave";
import { Button, FormError, Skeleton } from "@/ui";

import { Preview } from "./Preview";
import { RecoverDialog, type Recovering } from "./RecoverDialog";
import { blocksAsText, type Names } from "./text";
import { UnsentGate } from "./Unsent";
import { useLastGood, useRecover, type Offered } from "./use-recovery";

/** What a linked page is called, as far as the reader's tree knows it. */
function useNames(): Names {
  const tree = useTree();
  return {
    title: (page) => (tree.status === "ready" ? (tree.tree.byId.get(page)?.title ?? null) : null),
  };
}

const prose = "max-w-[36rem] text-base text-pretty";

type Copied = "no" | "copied" | "failed";

/** The whole version as plain text, for somebody who wants it elsewhere whatever becomes of the page. */
function CopyAsText({ version, names }: { version: LastGoodBody; names: Names }) {
  const [copied, setCopied] = useState<Copied>("no");
  const copy = async () => {
    setCopied((await copyText(blocksAsText(version.blocks, names))) ? "copied" : "failed");
  };
  const said: Record<Copied, string> = {
    no: "",
    copied: copyOutcome.copied,
    failed: "This browser did not let Zettel copy. Select the text below and copy it yourself.",
  };
  return (
    <>
      <Button onClick={() => void copy()}>Copy as text</Button>
      <p role="status" className="text-sm text-ink-muted">
        {said[copied]}
      </p>
    </>
  );
}

/** What a damaged page can be recovered with: a version, or nothing at all. */
interface Target {
  from: PageVersion | null;
  /** As it reads after "the page gets". */
  what: string;
}

/** What the server offers now, or `null` when it offers nothing to recover with. */
function targetOf(offered: Offered): Target | null {
  if (offered.is === "nothing") return { from: null, what: "no text at all" };
  if (offered.is !== "version") return null;
  const { version, at } = offered.version;
  return { from: version, what: `the text it had on ${formatMoment(at)}` };
}

/** Whether the focus is nowhere: what had it has gone from the page. */
const focusIsLost = () =>
  document.activeElement === null || document.activeElement === document.body;

/**
 * Somebody else has recovered the page while this was on screen. Whatever the person was about to
 * do here is over, so the sentence takes the focus that it left behind, and is said. Text of
 * theirs that was not saved is not on the recovered page: reloading gives up the page it is on,
 * so it comes first here as well.
 */
function RecoveredElsewhere({ unsent }: { unsent: UnsentText | null }) {
  const sentence = useRef<HTMLParagraphElement>(null);
  const [dealt, setDealt] = useState(false);
  useEffect(() => {
    const take = () => {
      if (focusIsLost()) sentence.current?.focus();
    };
    take();
    // A dialog that closes gives the focus back to what opened it, a moment later. That is gone.
    const later = requestAnimationFrame(take);
    return () => cancelAnimationFrame(later);
  }, []);
  return (
    <>
      <p ref={sentence} tabIndex={-1} role="status" className={`${prose} outline-none`}>
        This page can be read again: somebody has recovered it in the meantime.{" "}
        {unsent === null
          ? "Reload to see it."
          : "What you typed here and was not saved is not on it. Copy it before you reload, and add it to the page again afterwards."}
      </p>
      {unsent !== null && <UnsentGate unsent={unsent} onDealt={setDealt} />}
      <div>
        <Button disabled={unsent !== null && !dealt} onClick={reload}>
          Reload page
        </Button>
      </div>
    </>
  );
}

interface OfferProps {
  offered: Offered;
  names: Names;
  mayRecover: boolean;
  unsent: UnsentText | null;
  /** The person wants the page recovered with what is offered. */
  onAsk: () => void;
}

/** A version that can be read: when it is from, the ways to take it, and the version itself. */
function Version({ version, names, mayRecover, onAsk }: OfferProps & { version: LastGoodBody }) {
  const when = formatMoment(version.at);
  return (
    <>
      <p className={prose}>
        The newest version of this page that can still be read is from{" "}
        <time dateTime={version.at} className="font-medium">
          {when}
        </time>
        . It is shown below. Nothing is changed until{" "}
        {mayRecover ? "you recover it" : "somebody who may change this page recovers it"}.
      </p>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        {mayRecover && (
          <Button variant="primary" onClick={onAsk}>
            Recover this version…
          </Button>
        )}
        <CopyAsText version={version} names={names} />
      </div>
      <div className="border-t border-line pt-5">
        <Preview
          blocks={version.blocks}
          under={2}
          names={names}
          label={`The page as it was on ${when}`}
        />
      </div>
    </>
  );
}

/** What the server offers for the page, in the state it is in. */
function Offer(props: OfferProps): ReactNode {
  const { offered, mayRecover, unsent, onAsk } = props;
  switch (offered.is) {
    case "loading":
      return (
        <div role="status" aria-label="Looking for a version that can be read" aria-busy="true">
          <Skeleton className="w-4/5" />
          <Skeleton className="mt-4 w-3/5" />
        </div>
      );
    case "failed":
      return (
        <>
          <FormError>
            Could not look for a version that can be read. {errorMessage(offered.error)}
          </FormError>
          <div>
            <Button onClick={offered.retry} loading={offered.retrying}>
              Try again
            </Button>
          </div>
        </>
      );
    case "recovered":
      return <RecoveredElsewhere unsent={unsent} />;
    case "nothing":
      return (
        <>
          <p className={prose}>
            No earlier version of this page can be read either. Its title, its place and the pages
            inside it are not affected.{" "}
            {mayRecover
              ? "You can start the page again without text."
              : "Somebody who may change this page can start it again without text."}
          </p>
          {mayRecover && (
            <div>
              <Button onClick={onAsk}>Start again with an empty page…</Button>
            </div>
          )}
        </>
      );
    case "version":
      return <Version {...props} version={offered.version} />;
  }
}

export interface RecoveryProps {
  page: PageId;
  /** What the reader may do with the page: only who may change it can recover it. */
  level: AccessLevel;
  /** What the reader typed here that the server never got, or `null`. */
  unsent: UnsentText | null;
}

/** What stands behind the question once this tab has sent the request. */
const mine: Record<Exclude<Recovering, "asking">, string> = {
  pending: "Recovering the page…",
  done: "You have recovered this page. Reload to see it.",
};

/**
 * Under a page whose text is damaged on the server: what happened, the newest version that can
 * still be read, and the way to put the page back to it. Nothing is changed by looking. Text of
 * the reader's own that was not saved is offered for copying before the page it is on is given
 * up, whoever recovers the page.
 */
export function Recovery({ page, level, unsent }: RecoveryProps) {
  const offered = useLastGood(page);
  const names = useNames();
  const [asking, setAsking] = useState(false);
  /** What this tab asked the server to recover the page with. */
  const [sent, setSent] = useState<Target | null>(null);
  // The page is loaded anew: the text that is open here belongs to what was given up.
  const recover = useRecover(page, reload);
  // From the moment the request is sent, this tab is who recovers the page: what the workspace
  // says of the page meanwhile is about that, and not about somebody else. It has recovered it
  // only once the server has said so.
  const isMine = recover.isPending || recover.isSuccess;
  // The question is about what is offered now: a version that the server refused is not asked
  // for a second time, and once somebody else has recovered the page there is nothing to ask.
  const target = isMine ? sent : targetOf(offered);
  const state: Recovering = recover.isSuccess ? "done" : recover.isPending ? "pending" : "asking";
  return (
    <section className="mt-8 flex flex-col gap-4 border-t border-line pt-5">
      <h2 className="text-lg leading-tight font-semibold">Recover this page</h2>
      {state !== "asking" ? (
        <p className={prose}>{mine[state]}</p>
      ) : (
        <Offer
          offered={offered}
          names={names}
          mayRecover={atLeastLevel(level, "edit")}
          unsent={unsent}
          onAsk={() => setAsking(true)}
        />
      )}
      {asking && target !== null && (
        <RecoverDialog
          what={target.what}
          unsent={unsent}
          state={state}
          failure={
            recover.error === null ? null : recover.explain(recover.variables, recover.error)
          }
          onRecover={() => {
            setSent(target);
            recover.mutate(target.from);
          }}
          onClose={() => {
            recover.reset();
            setAsking(false);
          }}
          onReload={reload}
        />
      )}
    </section>
  );
}

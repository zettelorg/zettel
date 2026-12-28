import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronLeft } from "lucide-react";
import { useEffect, useMemo, type ReactNode } from "react";

import { errorCode, errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import type { ApiErrorCode, BlockChange, CompareWith, KeptVersion } from "@/api/types";
import { ScrollStop, type BlockSources } from "@/features/blocks";
import { momentOf } from "@/lib/from-now";
import { Button, Callout, Icon, Skeleton, Switch } from "@/ui";

import { countsOf } from "./changes";
import { ChangedText } from "./changes-view";
import { changesQuery, pageTextQuery, type Where } from "./queries";
import { Summary } from "./summary";
import { causeWords, changeWords, contributorNames } from "./words";

interface FrameProps {
  /** What is shown, as the heading of this side. */
  title: ReactNode;
  about?: ReactNode;
  /** Beside the heading: what the text is compared with. It keeps its place whatever is shown. */
  choice?: ReactNode;
  /** Under the heading: what is different. */
  summary?: ReactNode;
  /** The way back to the list, where the two sides are two steps. */
  onBack: () => void;
  footer?: ReactNode;
  children: ReactNode;
}

/** One side of the dialog: a head that stays, the text below it, and what can be done with it. */
function Frame({ title, about, choice, summary, onBack, footer, children }: FrameProps) {
  return (
    <section aria-labelledby="history-shown" className="flex min-h-0 min-w-0 flex-1 flex-col">
      <header className="border-b border-line px-4.5 pt-3 pb-3 shell:px-8">
        {/* In the column of the text below, behind the margin that its marks stand in. */}
        <div className="mx-auto flex max-w-measure flex-col gap-2 shell:pl-7">
          <Button
            size="sm"
            variant="ghost"
            iconStart={<Icon icon={ChevronLeft} size="sm" />}
            className="-ml-2 self-start shell:hidden"
            onClick={onBack}
          >
            All versions
          </Button>
          <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-2">
            <div className="min-w-0 flex-1 basis-64 pr-9 shell:pr-0">
              <h3
                id="history-shown"
                tabIndex={-1}
                className="text-base font-semibold wrap-anywhere outline-none"
              >
                {title}
              </h3>
              {about != null && <p className="mt-0.5 text-sm text-ink-muted">{about}</p>}
            </div>
            {choice}
          </div>
          {summary}
        </div>
      </header>
      <div
        data-scrolls=""
        className="relative min-h-0 flex-1 overflow-y-auto px-4.5 pt-5 pb-10 shell:px-8"
      >
        {/* The text scrolls here, and may hold nothing that the Tab key stops at. */}
        <ScrollStop label="The text of the page. The arrow keys scroll it." />
        <div className="mx-auto max-w-measure">{children}</div>
      </div>
      {footer != null && (
        <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-line bg-sunken px-4.5 py-2.5">
          {footer}
        </footer>
      )}
    </section>
  );
}

/** In place of a text that has not arrived. Drawn only when that takes a moment. */
function Waiting() {
  return (
    <div
      role="status"
      aria-label="Loading this version"
      aria-busy="true"
      className="flex flex-col gap-4"
    >
      <Skeleton className="w-2/5" />
      <Skeleton className="w-11/12" />
      <Skeleton className="w-full" />
      <Skeleton className="w-4/5" />
      <Skeleton className="w-3/5" />
    </div>
  );
}

/** What the server says instead of a text, in the words of this screen. */
const refused: Partial<Record<ApiErrorCode, { title: string; text: string }>> = {
  not_found: {
    title: "This version is gone",
    text: "Older versions get fewer as they age, unless they have a name. Choose another one from the list.",
  },
  forbidden: {
    title: "You can no longer edit this page",
    text: "Only people who can edit a page can look at its older versions.",
  },
  page_damaged: {
    title: "The page cannot be read at the moment",
    text: "So nothing can be compared with it. Each version can still be compared with the one before it.",
  },
};

interface TroubleProps {
  error: Error;
  /** Asks again. */
  again: () => void;
  isAsking: boolean;
}

/** A text that could not be had: why, and what to do now. Said aloud, since it follows a choice. */
function Trouble({ error, again, isAsking }: TroubleProps) {
  const code = errorCode(error);
  const known = code === null ? undefined : refused[code];
  if (known !== undefined) {
    return (
      <div role="alert">
        <Callout tone="warn" title={known.title}>
          <p className="mt-0.5 text-pretty text-ink-muted">{known.text}</p>
        </Callout>
      </div>
    );
  }
  return (
    <div role="alert">
      <Callout
        tone="danger"
        title="This could not be loaded"
        action={
          <Button size="sm" loading={isAsking} onClick={again}>
            Try again
          </Button>
        }
      >
        <p className="mt-0.5 text-pretty text-ink-muted">{errorMessage(error)}</p>
      </Callout>
    </div>
  );
}

interface TextProps {
  query: { data: readonly BlockChange[] | undefined; error: Error | null; isFetching: boolean };
  again: () => void;
  compared: CompareWith;
  sources: BlockSources;
  /** What to say of a text without a block. */
  empty: string;
}

/**
 * Whether the server has said its last word about a text: it is gone, or closed to this reader.
 * What was read of it before is then no longer shown, and nothing is offered to do with it.
 */
function isOver(error: Error | null): boolean {
  const code = errorCode(error);
  return code === "not_found" || code === "forbidden";
}

/** The text, or what stands in its place while it is on its way or cannot be had. */
function Text({ query, again, compared, sources, empty }: TextProps) {
  if (query.error !== null && isOver(query.error)) {
    return <Trouble error={query.error} again={again} isAsking={query.isFetching} />;
  }
  if (query.data !== undefined) {
    if (query.data.length === 0) {
      return <p className="text-sm text-ink-muted">{empty}</p>;
    }
    // Compared with something else it is another text: what was unfolded of the last one is not.
    return (
      <ChangedText key={compared} changes={query.data} compared={compared} sources={sources} />
    );
  }
  if (query.error !== null) {
    return <Trouble error={query.error} again={again} isAsking={query.isFetching} />;
  }
  return <Waiting />;
}

/** The names and the reasons of a version, in the order they are read. */
function aboutOf(version: KeptVersion): string {
  const parts = [
    version.name === null ? null : momentOf(version.at),
    contributorNames(version.contributors) || null,
    changeWords[version.change],
    causeWords[version.cause],
  ];
  return parts.filter((part) => part !== null).join(" · ");
}

export interface VersionPreviewProps {
  where: Where;
  version: KeptVersion;
  compared: CompareWith;
  onCompared: (compared: CompareWith) => void;
  sources: BlockSources;
  onBack: () => void;
  /** What can be done with the version, once its text is there. */
  footer: ReactNode;
}

/**
 * A page as it was in one version, with what is different marked: from the version before it, or
 * from the page now. A version that is gone by the time it is asked for says so, and the list is
 * read again, which no longer has it.
 */
export function VersionPreview({
  where,
  version,
  compared,
  onCompared,
  sources,
  onBack,
  footer,
}: VersionPreviewProps) {
  const client = useQueryClient();
  const asked = useQuery(changesQuery(where, version.id, compared));
  const isGone = errorCode(asked.error) === "not_found";
  const isShown = !isOver(asked.error);
  useEffect(() => {
    if (!isGone) return;
    void client.invalidateQueries({
      queryKey: keys.versions(where.workspace_id, where.page_id),
      exact: true,
    });
  }, [isGone, client, where.workspace_id, where.page_id]);
  const blocks = isShown ? asked.data?.blocks : undefined;
  return (
    <Frame
      title={version.name ?? momentOf(version.at)}
      about={aboutOf(version)}
      onBack={onBack}
      footer={isShown ? footer : null}
      choice={
        isShown && (
          <Switch
            label="Compare with the page now"
            checked={compared === "now"}
            onCheckedChange={(checked) => onCompared(checked ? "now" : "before")}
            className="shrink-0 text-sm"
          />
        )
      }
      summary={blocks !== undefined && <Summary counts={countsOf(blocks)} against={compared} />}
    >
      <Text
        query={{ data: blocks, error: asked.error, isFetching: asked.isFetching }}
        again={() => void asked.refetch()}
        compared={compared}
        sources={sources}
        empty="Nothing was on the page."
      />
    </Frame>
  );
}

export interface NowPreviewProps {
  where: Where;
  /** The newest version that is kept, `null` when there is none, `undefined` until that is known. */
  newest: KeptVersion | null | undefined;
  sources: BlockSources;
  onBack: () => void;
}

const NOW_ABOUT = "The page as it is. What was typed in the last minutes has no version yet.";

/** The page as it is now, with what changed since its newest version. */
function NowSince({ where, newest, sources, onBack }: NowPreviewProps & { newest: KeptVersion }) {
  const asked = useQuery(changesQuery(where, newest.id, "now"));
  const blocks = asked.data?.blocks;
  return (
    <Frame
      title="Now"
      about={NOW_ABOUT}
      onBack={onBack}
      summary={blocks !== undefined && <Summary counts={countsOf(blocks)} against="last" />}
    >
      <Text
        query={{ data: blocks, error: asked.error, isFetching: asked.isFetching }}
        again={() => void asked.refetch()}
        compared="before"
        sources={sources}
        empty="Nothing is on the page."
      />
    </Frame>
  );
}

/** The page as it is now, when no version is kept that it could be compared with. */
function NowAlone({ where, sources, onBack }: Omit<NowPreviewProps, "newest">) {
  const asked = useQuery(pageTextQuery(where));
  const blocks = asked.data?.blocks;
  const same = useMemo(
    () => blocks?.map((block): BlockChange => ({ change: "same", block })),
    [blocks],
  );
  return (
    <Frame title="Now" about={NOW_ABOUT} onBack={onBack}>
      <Text
        query={{ data: same, error: asked.error, isFetching: asked.isFetching }}
        again={() => void asked.refetch()}
        compared="before"
        sources={sources}
        empty="Nothing is on the page."
      />
    </Frame>
  );
}

export function NowPreview({ newest, ...rest }: NowPreviewProps) {
  if (newest === undefined) {
    return (
      <Frame title="Now" about={NOW_ABOUT} onBack={rest.onBack}>
        <Waiting />
      </Frame>
    );
  }
  return newest === null ? <NowAlone {...rest} /> : <NowSince {...rest} newest={newest} />;
}

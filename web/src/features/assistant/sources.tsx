import { Link } from "@tanstack/react-router";

import { pageRef } from "@/api/page-ref";
import type { AiSource, AiTurn } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { useAppShell } from "@/ui";

import { citedIn } from "./answer";

/**
 * The pages behind an answer: those that it names, and those that the model has read for it. The
 * server says which these are, by what it gave the model: a page that was only in the list of a
 * search and is named nowhere is left out here.
 */
export function shownSources({ answer, sources, looked_up: lookedUp }: AiTurn): AiSource[] {
  const cited = citedIn(answer);
  const read = new Set(
    lookedUp.flatMap((lookup) =>
      lookup.at === "page" && lookup.page.kind === "readable" ? [lookup.page.id] : [],
    ),
  );
  return sources.filter(
    ({ number, page }) => cited.has(number) || (page.kind === "readable" && read.has(page.id)),
  );
}

export function Sources({ turn }: { turn: AiTurn }) {
  const { slug } = useWorkspace();
  const { closeSidebar } = useAppShell();
  const sources = shownSources(turn);
  if (sources.length === 0) return null;
  return (
    <section aria-label="Sources" className="mt-3 border-t border-line pt-2">
      <ul className="grid gap-px">
        {sources.map(({ number, page }) => (
          <li key={number} className="flex min-w-0 items-baseline gap-2 text-xs">
            <span className="as-number">{number}</span>
            {page.kind === "readable" ? (
              <Link
                to="/w/$slug/p/$pageRef"
                params={{ slug, pageRef: pageRef(page) }}
                onClick={closeSidebar}
                className="min-w-0 truncate rounded-xs py-0.5 text-accent-text hover:underline"
              >
                {page.icon !== null && <span aria-hidden="true">{page.icon} </span>}
                {page.title === "" ? "Untitled" : page.title}
              </Link>
            ) : (
              <span className="py-0.5 text-ink-muted">A page that you cannot open any more</span>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

import type { PathStep, SearchHit, SearchReason } from "@/api/types";
import { shortPath } from "@/features/home";
import { PageGlyph, UNTITLED } from "@/features/tree";

import { TextParts } from "./text-parts";

/** A step of the way down to a page, in words. One the reader may not open has no name. */
const stepName = (step: PathStep): string => {
  switch (step.step) {
    case "space":
      return step.name;
    case "page":
      return step.title === "" ? UNTITLED : step.title;
    case "hidden":
      return "…";
  }
};

/** Why a page is listed although it is not quite what was typed, or `null` when it is. */
export function reasonWords(reason: SearchReason): string | null {
  switch (reason.why) {
    case "as_typed":
      return null;
    case "respelled":
      return "Found with another spelling";
    case "without":
      return `Without ${reason.words.map((word) => `“${word}”`).join(", ")}`;
  }
}

/**
 * A page the server found: its title, with another name of it when that is what fitted, where it
 * is, and the piece of its text around what was found. A step of the way that the reader may not
 * open is three dots: they are told that something is there, and not what.
 */
export function HitRow({ hit }: { hit: SearchHit }) {
  const { page, title, name, path, snippet, reason } = hit;
  const why = reasonWords(reason);
  return (
    <>
      <PageGlyph icon={page.icon} />
      <span dir="auto" className="min-w-0 truncate text-left font-medium">
        {page.title === "" ? (
          <span className="text-ink-faint">{UNTITLED}</span>
        ) : (
          <TextParts parts={title} />
        )}
        {name !== null && (
          <span className="font-normal text-ink-muted">
            {" "}
            also <TextParts parts={name} />
          </span>
        )}
      </span>
      <span
        dir="auto"
        className="col-start-2 row-start-2 min-w-0 truncate text-xs text-ink-muted shell:col-start-3 shell:row-start-1 shell:max-w-64"
      >
        {shortPath(path.map(stepName))}
      </span>
      {snippet !== null && (
        <span
          dir="auto"
          // A long address has no place to break, and would push what was found out of the row.
          className="col-span-2 col-start-2 line-clamp-2 text-left text-sm wrap-anywhere text-ink-muted"
        >
          {snippet.start === "cut" && "… "}
          <TextParts parts={snippet.parts} />
          {snippet.end === "cut" && " …"}
        </span>
      )}
      {why !== null && <span className="col-span-2 col-start-2 text-xs text-ink-muted">{why}</span>}
    </>
  );
}

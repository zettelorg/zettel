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
 * What a page says of itself beside its title, in few words: why it is listed although it is not
 * quite what was typed, and that the search did not reach all of it. The server's own reason
 * comes first, where it has one: it says more than that the page is only similar.
 */
export function hintsOf({ reason, certainty, coverage }: SearchHit): string[] {
  const why = reasonWords(reason) ?? (certainty === "guessed" ? "Similar to what you typed" : null);
  const part = coverage === "in_part" ? "Only the first part of this long page is searched" : null;
  return [why, part].flatMap((hint) => (hint === null ? [] : [hint]));
}

/**
 * A page the server found: its title, with another name of it when that is what fitted, where it
 * is, and the piece of its text around what was found. A step of the way that the reader may not
 * open is three dots: they are told that something is there, and not what.
 */
export function HitRow({ hit }: { hit: SearchHit }) {
  const { title, title_parts, found_as, path, snippet } = hit;
  const hints = hintsOf(hit);
  return (
    <>
      <PageGlyph icon={hit.icon} />
      <span dir="auto" className="min-w-0 truncate text-left font-medium">
        {title === "" ? (
          <span className="text-ink-faint">{UNTITLED}</span>
        ) : (
          <TextParts parts={title_parts} />
        )}
        {found_as !== null && (
          <span className="font-normal text-ink-muted">
            {" "}
            also <TextParts parts={found_as} />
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
      {hints.length > 0 && (
        <span className="col-span-2 col-start-2 text-xs text-pretty text-ink-muted">
          {hints.join(" · ")}
        </span>
      )}
    </>
  );
}

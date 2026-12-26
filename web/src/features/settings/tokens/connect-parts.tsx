import { createContext, use, useId, type ReactNode } from "react";

import { CopyField } from "@/ui";

import { textLink } from "../shared/frame";
import { MASK, type Line, type Target } from "./connect-lines";

/** What every way to connect a program is made from. */
export interface Connecting {
  target: Target;
  /**
   * The token, while its dialog shows it. It is copied with the lines that need it, and shown in
   * none. `null` when the lines are looked up again later.
   */
  token: string | null;
}

export interface CopyableProps {
  line: Line;
  description?: ReactNode;
  /** For the one line of a step, whose title says what the line is for. */
  hideLabel?: boolean;
}

export function Copyable({ line, description, hideLabel = false }: CopyableProps) {
  return (
    <CopyField
      label={line.label}
      hideLabel={hideLabel}
      value={line.copied}
      // Only a line with the token in it shows something else than it copies.
      {...(line.shown !== line.copied && { shown: line.shown })}
      description={description}
    />
  );
}

/** What to do with the token that a line needs: it is copied along, or the person puts it in. */
export function aboutTokenIn(token: string | null): string {
  return token === null
    ? `Put your token where the line has ${MASK}: it was shown only when the token was made.`
    : "The token is copied with it, and not shown here.";
}

/** Where the person gets the token to paste. */
export function tokenFrom(token: string | null): string {
  return token === null ? "the one you copied when you made it" : "the one from the field above";
}

/** Steps in the order they are done. */
export function Steps({ children }: { children: ReactNode }) {
  return <ol className="flex list-decimal flex-col gap-5 pl-5 text-sm">{children}</ol>;
}

export function Step({ title, children }: { title: string; children?: ReactNode }) {
  const titleId = useId();
  return (
    // The item itself stays a list item, which is what draws its number.
    <li aria-labelledby={titleId} className="pl-1 marker:font-medium marker:text-ink-muted">
      <div className="flex flex-col gap-2.5">
        <p id={titleId} className="text-sm font-medium text-ink">
          {title}
        </p>
        {children}
      </div>
    </li>
  );
}

/** A sentence that goes with a step and is no line to copy. */
export function Remark({ children }: { children: ReactNode }) {
  return <p className="text-sm text-ink-muted">{children}</p>;
}

/**
 * The level of the heading of a way: one below the heading that the guide stands under, which is
 * the title of a dialog in one place and a heading inside a dialog in another.
 */
export type WayHeading = 3 | 4;
export const WayHeadingLevel = createContext<WayHeading>(3);

export interface WayProps {
  title: string;
  /** What this way costs or needs, before anybody starts on it. */
  about?: ReactNode;
  children: ReactNode;
}

/** One way to connect a program, where there are two. */
export function Way({ title, about, children }: WayProps) {
  const titleId = useId();
  const Heading = use(WayHeadingLevel) === 3 ? "h3" : "h4";
  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-3">
      <Heading id={titleId} className="text-sm font-semibold text-ink">
        {title}
      </Heading>
      {about !== undefined && <p className="text-sm text-ink-muted">{about}</p>}
      {children}
    </section>
  );
}

/** A link to somewhere outside Zettel, which opens beside it: the dialog holds a token. */
export function Outside({ to, children }: { to: string; children: ReactNode }) {
  return (
    <a href={to} target="_blank" rel="noopener noreferrer" className={textLink}>
      {children}
    </a>
  );
}

import type { ImportFile } from "@/api/types";
import { ChevronRight } from "lucide-react";
import { createContext, use, useEffect, useId, useRef, useState, type ReactNode } from "react";

import { Button, cx, Icon } from "@/ui";
import { focusShown } from "@/lib/focus";

/** Whether the focus is in a question that was asked over the page: a dialog. */
const isInQuestion = (at: Element | null): boolean =>
  at?.closest('[role="dialog"], [role="alertdialog"]') != null;

/** As many frames as a question is given to close over a step that has changed under it. */
const FRAMES_TO_CLOSE = 30;

/** What tells a step whether it is the first on the screen, or takes the place of another. */
function createStage() {
  let begun = false;
  return {
    /**
     * A step has been drawn. Its heading gets the focus when it takes the place of another, so
     * that a screen reader says what has come and Tab goes on from there. Only when the focus was
     * on the import or nowhere: somebody who is elsewhere in the app keeps their place. A question
     * that the last step asked may still be closing over it, and what opened it is gone with that
     * step: the heading waits for it, and takes the focus that it leaves behind.
     */
    arrive: (heading: HTMLElement | null) => {
      const isFirst = !begun;
      begun = true;
      if (isFirst || heading === null) return;
      const steps = heading.closest("[data-import-steps]");
      // Nowhere, on the heading of the screen, which is where lost focus is sent, or in a step.
      const isOurs = (at: Element | null) =>
        at === null || at === document.body || at.tagName === "H1" || steps?.contains(at) === true;
      let frames = FRAMES_TO_CLOSE;
      const take = () => {
        const at = document.activeElement;
        if (isInQuestion(at) && frames > 0) {
          frames -= 1;
          requestAnimationFrame(take);
        } else if (isOurs(at)) {
          focusShown(heading);
        }
      };
      take();
    },
  };
}

const StageContext = createContext<ReturnType<typeof createStage> | null>(null);

/** Where the steps of an import are drawn, one at a time. */
export function Stage({ children }: { children: ReactNode }) {
  const [stage] = useState(createStage);
  return (
    <StageContext value={stage}>
      <div data-import-steps>{children}</div>
    </StageContext>
  );
}

/** The heading of a step of the import. */
export function StepHeading({ children }: { children: ReactNode }) {
  const heading = useRef<HTMLHeadingElement>(null);
  const stage = use(StageContext);
  useEffect(() => stage?.arrive(heading.current), [stage]);
  return (
    <h2
      ref={heading}
      tabIndex={-1}
      className="text-lg leading-tight font-semibold text-balance outline-none"
    >
      {children}
    </h2>
  );
}

/** A paragraph of a step, no wider than reads well. */
export function Prose({ muted = false, children }: { muted?: boolean; children: ReactNode }) {
  return (
    <p className={cx("max-w-[36rem] text-base text-pretty", muted ? "text-ink-muted" : "text-ink")}>
      {children}
    </p>
  );
}

export interface BarProps {
  /** What is progressing: "Upload". */
  label: string;
  value: number;
  max: number;
  /** The same in words, for a screen reader: "312 MB of 2.0 GB". */
  text: string;
}

/** How far something is, as a bar. It fills from the side that the text starts on. */
export function Bar({ label, value, max, text }: BarProps) {
  const part = max > 0 ? Math.min(Math.max(value / max, 0), 1) : 0;
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={Math.min(value, max)}
      aria-valuetext={text}
      className="h-1.5 w-full max-w-[36rem] overflow-hidden rounded-full bg-pressed"
    >
      <div
        className="h-full rounded-full bg-accent transition-[width] duration-300 ease-out"
        style={{ width: `${part * 100}%` }}
      />
    </div>
  );
}

/** One line of a list of numbers: what is counted, and how many. */
export interface Figure {
  what: ReactNode;
  /** A second line, said once: what that means. */
  note?: ReactNode;
  count: string;
}

/** Numbers with what they count, one to a line, the numbers under each other. */
export function Figures({ figures }: { figures: readonly Figure[] }) {
  return (
    <dl className="max-w-[36rem] divide-y divide-line text-base">
      {figures.map(({ what, note, count }, at) => (
        <div key={at} className="flex items-baseline justify-between gap-6 py-2">
          <dt className="min-w-0">
            {what}
            {note != null && <span className="block text-sm text-ink-muted">{note}</span>}
          </dt>
          <dd className="shrink-0 font-medium tabular-nums">{count}</dd>
        </div>
      ))}
    </dl>
  );
}

/** A part of a step, under a heading of its own. */
export function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <h3 className="text-base font-semibold">{title}</h3>
      {children}
    </section>
  );
}

/** The name of a file, in the direction of its own script. */
export function FileTitle({ name }: { name: string }) {
  return <bdi className="font-medium wrap-anywhere">“{name}”</bdi>;
}

/** What the file of an import is called. An admin does not see it: it is the title of a note. */
export function ExportTitle({ file, first = false }: { file: ImportFile; first?: boolean }) {
  if (file.is === "shown") return <FileTitle name={file.name} />;
  return first ? "The export" : "the export";
}

export interface FoldedProps {
  /** What the button says while it is closed: "Show the 88 notes one by one". */
  show: string;
  /** And while it is open. */
  hide: string;
  children: ReactNode;
}

/**
 * Something long that most people do not need: closed until it is asked for, so that what
 * follows it stays within reach. What is in it is not drawn, and asks the server nothing, before.
 */
export function Folded({ show, hide, children }: FoldedProps) {
  const id = useId();
  const [open, setOpen] = useState(false);
  return (
    <div className="flex flex-col gap-3">
      <div>
        <Button
          size="sm"
          aria-expanded={open}
          aria-controls={id}
          iconStart={
            <Icon icon={ChevronRight} className={cx("transition-transform", open && "rotate-90")} />
          }
          onClick={() => setOpen((was) => !was)}
        >
          {open ? hide : show}
        </Button>
      </div>
      <div id={id} className="flex flex-col gap-3 empty:hidden">
        {open && children}
      </div>
    </div>
  );
}

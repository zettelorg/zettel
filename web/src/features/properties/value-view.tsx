import { Check } from "lucide-react";

import type { PropertyKind, PropertyValue } from "@/api/types";
import { TagChip } from "@/features/tags";
import { signOf } from "@/features/tree";
import { Avatar, cx, Icon } from "@/ui";

import { daysText } from "./format";
import { numbers } from "./numbers";

/** Whether a kind is written by itself, so that its value is one line of text. */
export const isWritten = (kind: PropertyKind): boolean =>
  kind === "text" || kind === "number" || kind === "url";

export function TickMark({ ticked }: { ticked: boolean }) {
  return (
    <span
      aria-hidden="true"
      className={cx(
        "grid size-4 shrink-0 place-items-center rounded-xs border-[1.5px]",
        ticked ? "border-accent bg-accent text-on-accent" : "border-line-control",
      )}
    >
      {ticked && <Icon icon={Check} size="xs" strokeWidth={3} />}
    </span>
  );
}

const chips = "flex min-w-0 flex-wrap items-center gap-1";

/** An address without what says nothing to a person. */
const shortUrl = (url: string) =>
  url.replace(/^(?:https?:\/\/(?:www\.)?|mailto:|tel:)/i, "").replace(/\/$/, "");

function Url({
  url,
  isPlain = false,
  isReached = false,
}: { url: string } & Omit<ValueViewProps, "value">) {
  if (isPlain) return <span className="min-w-0 truncate">{shortUrl(url)}</span>;
  return (
    <a
      href={url}
      target="_blank"
      rel="noopener noreferrer nofollow"
      tabIndex={isReached ? undefined : -1}
      // A press on the address goes there, and one beside it is for the cell.
      onPointerUp={(event) => event.stopPropagation()}
      onClick={(event) => event.stopPropagation()}
      className="min-w-0 truncate rounded-xs text-accent-text underline decoration-line-strong underline-offset-2"
    >
      {shortUrl(url)}
    </a>
  );
}

function Pages({ value }: { value: Extract<PropertyValue, { kind: "relation" }> }) {
  return (
    <span className={cx(chips, "gap-x-2.5")}>
      {value.pages.map(({ id, title, icon, kind }) => (
        <span key={id} className="flex min-w-0 items-center gap-1">
          {icon === null ? (
            <Icon icon={signOf(kind)} size="sm" className="text-ink-faint" />
          ) : (
            <span aria-hidden="true">{icon}</span>
          )}
          <bdi className="truncate underline decoration-line-strong underline-offset-2">
            {title || "Untitled"}
          </bdi>
        </span>
      ))}
      {value.has_hidden && <span className="text-ink-faint">Pages you cannot open</span>}
    </span>
  );
}

export interface ValueViewProps {
  value: PropertyValue | null;
  /** Inside of something that is pressed as a whole, such as a card: an address is no link there. */
  isPlain?: boolean | undefined;
  /** Whether Tab goes to an address in it: where nothing around it takes the keyboard. */
  isReached?: boolean | undefined;
}

/**
 * A value, as it is shown wherever one is: in a cell, on a card and under the title of a page. Nothing in it can be
 * pressed but an address. It draws nothing for a page without a value.
 */
export function ValueView({ value, isPlain, isReached = false }: ValueViewProps) {
  switch (value?.kind) {
    case undefined:
      return null;
    case "text":
      return (
        <span dir="auto" className="min-w-0 wrap-anywhere whitespace-pre-wrap">
          {value.text}
        </span>
      );
    case "url":
      return <Url url={value.url} isPlain={isPlain} isReached={isReached} />;
    case "number":
      return <span className="tabular-nums">{numbers.show(value.number)}</span>;
    case "checkbox":
      return (
        <>
          <TickMark ticked={value.ticked} />
          <span className="sr-only">{value.ticked ? "Yes" : "No"}</span>
        </>
      );
    case "date":
      return <span className="tabular-nums">{daysText(value.day, value.last_day)}</span>;
    case "select":
      return <TagChip tag={value.option} />;
    case "multi_select":
      return (
        <span className={chips}>
          {value.options.map((option) => (
            <TagChip key={option.id} tag={option} />
          ))}
        </span>
      );
    case "tags":
      return (
        <span className={chips}>
          {value.tags.map((tag) => (
            <TagChip key={tag.id} tag={tag} />
          ))}
        </span>
      );
    case "person":
      return (
        <span className={cx(chips, "gap-x-2.5")}>
          {value.people.map(({ user_id, display_name }) => (
            <span key={user_id} className="flex min-w-0 items-center gap-1.5">
              <Avatar name={display_name} size="xs" decorative />
              <bdi className="truncate">{display_name}</bdi>
            </span>
          ))}
        </span>
      );
    case "relation":
      return <Pages value={value} />;
  }
}

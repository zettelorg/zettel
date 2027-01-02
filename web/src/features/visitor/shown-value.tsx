import { Check, FileText, Table2, User } from "lucide-react";
import type { ReactNode } from "react";

import { today, utcOf } from "@/api/days";
import type { Day, PublicPageRef, PublicValue } from "@/api/types";
import { type BlockSources, InlineText, noSources, UNTITLED } from "@/features/blocks";
import { Icon, Tag } from "@/ui";

import { leavingOf } from "./address";

/** Somebody who is not in the workspace, as a mention of them in a text says it. */
export const SOMEBODY = "Someone";

const number = new Intl.NumberFormat(undefined, { maximumFractionDigits: 15 });
const short = { timeZone: "UTC", day: "numeric", month: "short" } as const;
const inYear = new Intl.DateTimeFormat(undefined, short);
const ofYear = new Intl.DateTimeFormat(undefined, { ...short, year: "numeric" });

/** The year is left out while it is this one. */
function daysText(first: Day, last: Day | null): string {
  const year = today().slice(0, 4);
  const isNow = [first, last ?? first].every((day) => day.slice(0, 4) === year);
  const form = isNow ? inYear : ofYear;
  return last === null ? form.format(utcOf(first)) : form.formatRange(utcOf(first), utcOf(last));
}

/** An address without what says nothing to a person. */
const shortUrl = (url: string) =>
  url.replace(/^(?:https?:\/\/(?:www\.)?|mailto:|tel:)/i, "").replace(/\/$/, "");

/** How an address of another site is drawn in a text here. */
const asInText: BlockSources = {
  ...noSources,
  leaving: (href) => leavingOf(href, window.location.origin),
};

/** An address, as a link in a text is: with the sign that it leaves this site. */
const Url = ({ url }: { url: string }) => (
  <InlineText
    text={[{ type: "text", text: shortUrl(url), marks: [{ type: "link", href: url }] }]}
    sources={asInText}
  />
);

/** The icon of a page, or the sign for what it is. */
export function PageSign({ icon, kind }: Pick<PublicPageRef, "icon" | "kind">) {
  if (icon === null) {
    return (
      <Icon icon={kind === "database" ? Table2 : FileText} className="shrink-0 text-ink-faint" />
    );
  }
  return (
    <span aria-hidden="true" className="grid size-4 shrink-0 place-items-center leading-none">
      {icon}
    </span>
  );
}

const several = (children: ReactNode) => <span className="vd-several">{children}</span>;

export interface ValueProps {
  value: PublicValue;
  hrefOf: (page: PublicPageRef) => string;
}

/** A value, for a visitor: as a member sees it, by names alone. */
export function ShownValue({ value, hrefOf }: ValueProps) {
  switch (value.kind) {
    case "text":
      return (
        <span dir="auto" className="wrap-anywhere whitespace-pre-wrap">
          {value.text}
        </span>
      );
    case "number":
      return <span className="tabular-nums">{number.format(value.number)}</span>;
    case "checkbox":
      return (
        <>
          {value.ticked && <Icon icon={Check} size="sm" strokeWidth={3} />}
          <span className="sr-only">{value.ticked ? "Yes" : "No"}</span>
        </>
      );
    case "date":
      return <span className="tabular-nums">{daysText(value.day, value.last_day)}</span>;
    case "select":
      return <Tag color={value.option.color}>{value.option.name}</Tag>;
    case "multi_select":
    case "tags": {
      const options = value.kind === "tags" ? value.tags : value.options;
      return several(
        options.map(({ name, color }) => (
          <Tag key={name} color={color}>
            {name}
          </Tag>
        )),
      );
    }
    case "person":
      return several(
        value.people.map((name, at) => (
          // Two people can have one name, and nothing else tells them apart here.
          <span key={at} className="inline-flex items-center gap-1">
            <Icon icon={User} size="sm" className="text-ink-faint" />
            <bdi>{name ?? SOMEBODY}</bdi>
          </span>
        )),
      );
    case "relation":
      return several(
        value.pages.map((page) => (
          <a
            key={page.page_id}
            href={hrefOf(page)}
            className="vd-link inline-flex items-center gap-1"
          >
            <PageSign {...page} />
            <bdi>{page.title || UNTITLED}</bdi>
          </a>
        )),
      );
    case "url":
      return <Url url={value.url} />;
  }
}

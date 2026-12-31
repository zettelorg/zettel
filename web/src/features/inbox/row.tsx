import { Link } from "@tanstack/react-router";
import { type LucideIcon, Mail, MailOpen } from "lucide-react";

import type { NamedInComments, Notification, NotificationState } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { When } from "@/features/settings";
import { pageRef, threadHash, UNTITLED } from "@/features/tree";
import { Avatar, cx, IconButton, VisuallyHidden } from "@/ui";

import type { Mark } from "./marking";
import { happened, saidIn, threadOf } from "./words";

/** What the button of a row does, by how its notification stands. */
const marks: Record<NotificationState, { to: NotificationState; icon: LucideIcon; label: string }> =
  {
    unread: { to: "read", icon: MailOpen, label: "Mark as read" },
    read: { to: "unread", icon: Mail, label: "Mark as unread" },
  };

export interface RowProps {
  told: Notification;
  /** What the people and the pages in the comments are called. */
  named: NamedInComments;
  onMark: (mark: Mark) => void;
}

/**
 * One notification: who did what on which page, when, and what they said. It is a link to that
 * place, and following it is reading it. The button beside it changes that without going there.
 */
export function Row({ told, named, onMark }: RowProps) {
  const { slug } = useWorkspace();
  const { page, about, at, id } = told;
  const { who, did } = happened(about);
  const said = saidIn(about, named);
  const thread = threadOf(told);
  const isUnread = told.state === "unread";
  const { to, icon, label } = marks[told.state];
  return (
    <li className="flex items-start gap-1 rounded-sm hover:bg-hover">
      <Link
        to="/w/$slug/p/$pageRef"
        params={{ slug, pageRef: pageRef({ id: page.page_id, title: page.title }) }}
        {...(thread !== null && { hash: threadHash(thread) })}
        onClick={() => {
          if (isUnread) onMark({ mark: "one", id, state: "read" });
        }}
        className="grid min-w-0 flex-1 grid-cols-[auto_minmax(0,1fr)] gap-x-2.5 rounded-sm px-2 py-2 text-sm text-ink-muted"
      >
        <Avatar name={who} tone={isUnread ? "ink" : "neutral"} decorative />
        <span className="min-w-0 wrap-anywhere">
          {isUnread && <VisuallyHidden>Unread:</VisuallyHidden>}{" "}
          <bdi className={cx("text-ink", isUnread && "font-semibold")}>{who}</bdi> {did}{" "}
          <bdi className={cx("text-ink", isUnread && "font-semibold")}>
            {page.icon !== null && `${page.icon} `}
            {page.title || UNTITLED}
          </bdi>
          {" · "}
          <When at={at} form="relative" />
          {said !== null && (
            <span dir="auto" className="mt-0.5 line-clamp-2 text-ink">
              {said}
            </span>
          )}
        </span>
      </Link>
      <IconButton
        icon={icon}
        label={label}
        className="mt-1.5"
        onClick={() => onMark({ mark: "one", id, state: to })}
      />
    </li>
  );
}

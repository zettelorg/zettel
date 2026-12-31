import { MessageCircleQuestionMark } from "lucide-react";

import { cx, Icon, sidebarRow, useAppShell } from "@/ui";

export interface AskRowProps {
  /** Whether the panel of the assistant is shown. */
  open: boolean;
  onToggle: () => void;
}

/** Opens the assistant from the sidebar, and closes it. On a narrow screen the drawer goes, so that it is seen. */
export function AskRow({ open, onToggle }: AskRowProps) {
  const { closeSidebar } = useAppShell();
  return (
    <button
      type="button"
      aria-pressed={open}
      className={cx(sidebarRow, "aria-pressed:bg-selected aria-pressed:text-selected-ink")}
      onClick={() => {
        closeSidebar();
        onToggle();
      }}
    >
      <Icon icon={MessageCircleQuestionMark} />
      <span className="min-w-0 flex-1 truncate text-left">Ask the assistant</span>
    </button>
  );
}

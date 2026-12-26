import { CircleAlert } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";

export interface FormErrorProps {
  /** The message. Nothing is rendered while it is empty, so it can sit in a form permanently. */
  children?: ReactNode;
  id?: string;
  className?: string;
  ref?: Ref<HTMLParagraphElement>;
}

/** An error for a whole form, announced when it appears. A field's own error is its `error` prop. */
export function FormError({ children, id, className, ref }: FormErrorProps) {
  if (children == null || children === false || children === "") return null;
  return (
    <p
      ref={ref}
      id={id}
      role="alert"
      className={cx(
        "flex items-start gap-2 rounded-sm bg-danger-soft px-2.5 py-2 text-sm text-danger",
        className,
      )}
    >
      <Icon icon={CircleAlert} className="mt-px" />
      <span className="min-w-0 text-ink">{children}</span>
    </p>
  );
}

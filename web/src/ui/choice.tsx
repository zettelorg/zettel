import { useId, type ReactNode } from "react";

import { cx } from "./cx";

/** What `Checkbox` and `Switch` share: a label, an optional second line, and where they go. */
export interface ChoiceChromeProps {
  /** Always given. `hideLabel` keeps it for screen readers when the design shows none. */
  label: ReactNode;
  /** A second line under the label, read once, as the control's description. */
  description?: ReactNode;
  hideLabel?: boolean | undefined;
  className?: string | undefined;
}

/**
 * Who holds the state. An owner that holds it also takes the changes, or shows it read-only;
 * `checked` alone would be a control that looks alive and never moves.
 */
export type ChoiceState =
  | { checked: boolean; onCheckedChange: (checked: boolean) => void; defaultChecked?: undefined }
  | { checked: boolean; readOnly: true; onCheckedChange?: undefined; defaultChecked?: undefined }
  | {
      checked?: undefined;
      defaultChecked?: boolean;
      onCheckedChange?: (checked: boolean) => void;
    };

/** The props of a Base UI control that `ChoiceState` replaces. */
export type ChoiceStateKeys = "checked" | "defaultChecked" | "onCheckedChange" | "readOnly";

/** What names the control. Spread it on the control. */
export interface ChoiceNaming {
  "aria-labelledby": string;
  "aria-describedby": string | undefined;
}

/** A larger target than the control itself: the control needs `relative`. */
export const choiceTarget = "relative after:absolute after:-inset-2";

interface ChoiceLabelProps extends ChoiceChromeProps {
  /** Whether the text comes before the control, as on a switch, or after, as on a checkbox. */
  text: "before" | "after";
  /** Classes for the text block, and for the label's own line in it. */
  textClassName: string;
  labelClassName?: string;
  /** Renders the control, with the props that name it. */
  children: (naming: ChoiceNaming) => ReactNode;
}

/**
 * The clickable row around a checkbox or a switch. The control sits inside the `<label>` for the
 * click, which would put the description in its name too, to be read twice. So the control is
 * named by the label's own line and described by the second.
 */
export function ChoiceLabel({
  label,
  description,
  hideLabel = false,
  className,
  text,
  textClassName,
  labelClassName = "block",
  children,
}: ChoiceLabelProps) {
  const labelId = useId();
  const descriptionId = useId();
  const control = children({
    "aria-labelledby": labelId,
    "aria-describedby": description == null ? undefined : descriptionId,
  });
  return (
    <label
      className={cx(
        "min-h-6 text-sm text-ink has-data-disabled:cursor-not-allowed has-data-disabled:opacity-50 pointer-coarse:min-h-10",
        className,
      )}
    >
      {text === "after" && control}
      <span className={hideLabel ? "sr-only" : textClassName}>
        <span id={labelId} className={labelClassName}>
          {label}
        </span>
        {description != null && (
          <span id={descriptionId} className="block text-xs text-ink-muted">
            {description}
          </span>
        )}
      </span>
      {text === "before" && control}
    </label>
  );
}

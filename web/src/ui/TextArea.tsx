import { Field } from "@base-ui/react/field";
import type { ComponentProps, Ref } from "react";

import { cx } from "./cx";
import { controlField } from "./recipes";
import { FieldFrame, takeChrome, type FieldChromeProps, type FieldControlProps } from "./TextField";

export interface TextAreaProps
  extends
    FieldChromeProps,
    Omit<FieldControlProps, "type" | "ref">,
    Pick<ComponentProps<"textarea">, "rows" | "cols" | "wrap"> {
  ref?: Ref<HTMLTextAreaElement>;
}

/**
 * `TextField` over several lines. It takes the same props and is wired the same way: everything
 * goes to the field's control, so a caller's `aria-describedby` joins the description and error.
 */
export function TextArea({ rows = 3, cols, wrap, ref, ...props }: TextAreaProps) {
  const { chrome, control } = takeChrome(props);
  return (
    <FieldFrame {...chrome}>
      <Field.Control
        {...control}
        render={<textarea ref={ref} rows={rows} cols={cols} wrap={wrap} />}
        className={cx(controlField, "block min-h-field resize-y px-2.5 py-1.5")}
      />
    </FieldFrame>
  );
}

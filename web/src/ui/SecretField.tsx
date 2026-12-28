import { Eye, EyeOff } from "lucide-react";
import { useState } from "react";

import { IconButton } from "./IconButton";
import { TextField, type TextFieldProps } from "./TextField";

export type SecretFieldProps = Omit<
  TextFieldProps,
  "type" | "end" | "iconStart" | "autoComplete" | "autoCapitalize" | "spellCheck"
>;

/**
 * A secret that is not the password of whoever types it, such as the key of a provider. It is hidden
 * like a password, with a button that shows it, and is no password field: a browser offers to keep
 * what is typed into one, and this belongs to the server alone. The dots come from `base.css`.
 */
export function SecretField(props: SecretFieldProps) {
  const [shown, setShown] = useState(false);
  return (
    <TextField
      {...props}
      type="text"
      data-masked={shown ? undefined : ""}
      autoComplete="off"
      autoCorrect="off"
      autoCapitalize="none"
      spellCheck={false}
      // For password managers that look at more than the kind of the field.
      data-1p-ignore=""
      data-lpignore="true"
      data-bwignore=""
      data-form-type="other"
      end={
        <IconButton
          icon={shown ? EyeOff : Eye}
          label="Show it"
          size="sm"
          pressed={shown}
          disabled={props.disabled ?? false}
          onClick={() => setShown(!shown)}
        />
      }
    />
  );
}

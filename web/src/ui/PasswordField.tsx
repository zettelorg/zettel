import { Eye, EyeOff } from "lucide-react";
import { useState } from "react";

import { IconButton } from "./IconButton";
import { TextField, type TextFieldProps } from "./TextField";

export interface PasswordFieldProps extends Omit<TextFieldProps, "type" | "end" | "iconStart"> {
  /** Tells a password manager whether to fill in the saved password or to offer a new one. */
  autoComplete: "current-password" | "new-password";
}

/** A password, with a button that shows it. A `TextField` in every other way. */
export function PasswordField(props: PasswordFieldProps) {
  const [shown, setShown] = useState(false);
  return (
    <TextField
      {...props}
      type={shown ? "text" : "password"}
      autoCapitalize="none"
      spellCheck={false}
      end={
        <IconButton
          icon={shown ? EyeOff : Eye}
          label="Show password"
          size="sm"
          pressed={shown}
          disabled={props.disabled ?? false}
          onClick={() => setShown(!shown)}
        />
      }
    />
  );
}

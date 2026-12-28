import { Eye, EyeOff } from "lucide-react";
import { useState } from "react";

import { IconButton } from "./IconButton";
import { TextField, type TextFieldProps } from "./TextField";

type HiddenFieldProps = Omit<TextFieldProps, "type" | "end" | "iconStart"> & {
  /** What the button that shows it is called. */
  reveal: string;
};

/**
 * What is typed as dots, with a button that shows it. Hidden it is a password field, which is what
 * every browser, every keyboard of a phone and every screen reader takes for "do not show this, do
 * not learn it, do not read it aloud". `PasswordField` and `SecretField` are this and nothing else.
 */
export function HiddenField({ reveal, ...props }: HiddenFieldProps) {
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
          label={reveal}
          size="sm"
          pressed={shown}
          disabled={props.disabled ?? false}
          onClick={() => setShown(!shown)}
        />
      }
    />
  );
}

export interface PasswordFieldProps extends Omit<TextFieldProps, "type" | "end" | "iconStart"> {
  /** Tells a password manager whether to fill in the saved password or to offer a new one. */
  autoComplete: "current-password" | "new-password";
}

/** A password, with a button that shows it. A `TextField` in every other way. */
export function PasswordField(props: PasswordFieldProps) {
  return <HiddenField {...props} reveal="Show password" />;
}

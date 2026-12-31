import { Eye, EyeOff } from "lucide-react";
import { useState } from "react";

import { SecretText } from "@/lib/secret-text";

import { IconButton } from "./IconButton";
import { TextField, type TextFieldProps } from "./TextField";

type Plain = "type" | "end" | "iconStart" | "value" | "onValueChange";

/** What is typed into such a field is a secret for whoever takes it, and no text. */
interface SecretValue {
  value?: SecretText;
  onValueChange?: (value: SecretText) => void;
}

type HiddenFieldProps = Omit<TextFieldProps, Plain> &
  SecretValue & {
    /** What the button that shows it is called. */
    reveal: string;
  };

/**
 * What is typed as dots, with a button that shows it. Hidden it is a password field, which is what
 * every browser, every keyboard of a phone and every screen reader takes for "do not show this, do
 * not learn it, do not read it aloud". `PasswordField` and `SecretField` are this and nothing else.
 */
export function HiddenField({ reveal, value, onValueChange, ...props }: HiddenFieldProps) {
  const [shown, setShown] = useState(false);
  return (
    <TextField
      {...props}
      {...(value !== undefined && { value: value.expose() })}
      {...(onValueChange !== undefined && {
        onValueChange: (text: string) => onValueChange(new SecretText(text)),
      })}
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

export interface PasswordFieldProps extends Omit<TextFieldProps, Plain>, SecretValue {
  /** Tells a password manager whether to fill in the saved password or to offer a new one. */
  autoComplete: "current-password" | "new-password";
}

/** A password, with a button that shows it. A `TextField` in every other way. */
export function PasswordField(props: PasswordFieldProps) {
  return <HiddenField {...props} reveal="Show password" />;
}

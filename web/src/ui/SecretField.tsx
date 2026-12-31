import type { ComponentProps } from "react";

import { HiddenField } from "./PasswordField";

export type SecretFieldProps = Omit<
  ComponentProps<typeof HiddenField>,
  "reveal" | "autoComplete" | "autoCorrect"
>;

/**
 * A secret that is not the password of whoever types it, such as the key of a provider. It is
 * hidden as a password is, in a password field. What is different is that it belongs to the server
 * alone: it asks the browser and the common password managers neither to fill it in nor to keep it.
 * What is typed is a `SecretText`, which no draft takes.
 * A browser may offer to keep it all the same, which no page can forbid.
 */
export function SecretField(props: SecretFieldProps) {
  return (
    <HiddenField
      {...props}
      reveal="Show it"
      autoComplete="off"
      autoCorrect="off"
      // For password managers that look at more than `autocomplete`.
      data-1p-ignore=""
      data-lpignore="true"
      data-bwignore=""
      data-form-type="other"
    />
  );
}

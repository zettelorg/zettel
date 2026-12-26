import { FormError } from "@/ui";

import type { Failure } from "./change";

/** The changes to a list that failed, one line each, above the list. */
export function Failures({ of }: { of: readonly Failure[] }) {
  return of.map(({ row, message }) => (
    <FormError key={row} className="mb-4">
      {message}
    </FormError>
  ));
}

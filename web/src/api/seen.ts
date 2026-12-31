import type { JsonRoutes, RouteTable } from "./route";
import type { ChangeRows, RowValues } from "./types";

/**
 * **Nothing goes over what somebody else has written unless the person was shown that.** So whoever puts a value in the place of
 * another one says which one that is, and the server refuses the change if another one is there by now. The document of the API
 * lets a program leave that out. The screens cannot: a request without it is no request here.
 */

/** Two fields of a body of which the second says what the first may replace: both, or neither. */
type Beside<Body, New extends string, Old extends string> =
  Body extends Partial<Record<New | Old, unknown>>
    ? Omit<Body, New | Old> &
        (Partial<Record<New | Old, never>> | Required<Pick<Body, (New | Old) & keyof Body>>)
    : Body;

/** A body that changes values, and says of each that it replaces what was there. */
export type Seen<Body> = Beside<Body, "values", "expected">;

export type SeenRows = Omit<ChangeRows, "rows"> & { rows: Seen<RowValues>[] };

/** What a request has to say, for a body of the document. */
type SaysWhatWasThere<Body> = Body extends ChangeRows
  ? SeenRows
  : "expected" extends keyof Body
    ? "values" extends keyof Body
      ? Seen<Body>
      : Body
    : "expected_relates_to" extends keyof Body
      ? Beside<Beside<Body, "name", "expected_name">, "relates_to", "expected_relates_to">
      : "expected_color" extends keyof Body
        ? Beside<Beside<Body, "name", "expected_name">, "color", "expected_color">
        : Body;

export type SeenRoutes<Routes extends RouteTable<Routes>> = {
  [Route in keyof JsonRoutes<Routes>]: {
    path: Routes[Route]["path"];
    query: Routes[Route]["query"];
    body: SaysWhatWasThere<Routes[Route]["body"]>;
    response: Routes[Route]["response"];
  };
};

interface Said {
  values?: Record<string, unknown>;
  expected?: Record<string, unknown>;
}

/** The same body, once it is known to say for each value what it replaces: a `was` of the server always does. */
export function seen<Body extends Said>(body: Body): Seen<Body>;
export function seen({ values, expected, ...rest }: Said): Seen<Said> {
  if (values === undefined) return rest;
  if (expected === undefined || Object.keys(values).some((name) => !(name in expected))) {
    throw new Error("a value would replace what nobody has seen");
  }
  return { ...rest, values, expected };
}

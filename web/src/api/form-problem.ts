import { waitText } from "@/lib/wait-text";

import { ApiError, errorCode, errorMessage } from "./errors";
import type { ApiErrorCode } from "./types";

/** A message, and where the form shows it: next to one of its inputs, or above its button. */
export interface Problem<Input extends string> {
  at: Input | "form";
  message: string;
}

/** A form's own sentence for a code, where the server's would not say what to do next. */
export type OwnWords = Partial<Record<ApiErrorCode, string>>;

function sentence(error: unknown, own: OwnWords): string {
  if (error instanceof ApiError && error.code === "rate_limited") return waitText(error.retryAfter);
  const code = errorCode(error);
  return (code === null ? undefined : own[code]) ?? errorMessage(error);
}

/** How a form reads a failed request. */
export interface FormWords<Input extends string> {
  /**
   * From the server's name for a part of the request (`ApiErrorBody.field`, as in
   * `account.with.email`) to the input that holds it.
   */
  inputs: Readonly<Record<string, Input>>;
  /** The input a code is about when the server names none: `{ slug_taken: "slug" }`. */
  about?: Partial<Record<ApiErrorCode, Input>>;
  own?: OwnWords;
}

/**
 * Where a failed request shows in a form, and in which words. A failure that is about no input of
 * this form is about the form as a whole. `null` while nothing failed.
 */
export function problemOf<Input extends string>(
  error: unknown,
  { inputs, about = {}, own = {} }: FormWords<Input>,
): Problem<Input> | null {
  if (error === null) return null;
  const field = error instanceof ApiError ? (error.body?.field ?? null) : null;
  const named = field !== null && Object.hasOwn(inputs, field) ? inputs[field] : undefined;
  const code = errorCode(error);
  const input = named ?? (code === null ? undefined : about[code]);
  return { at: input ?? "form", message: sentence(error, own) };
}

/** The message for one input, in the form `TextField` takes it: `error={messageAt(problem, "email")}`. */
export function messageAt<Input extends string>(
  problem: Problem<Input> | null,
  input: Input | "form",
): string | null {
  return problem?.at === input ? problem.message : null;
}

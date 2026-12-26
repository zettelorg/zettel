import { ApiError, errorCode, errorMessage } from "@/api/errors";
import type { ApiErrorCode } from "@/api/types";

/** A message, and where the form shows it: next to one of its inputs, or above its button. */
export interface Problem<Input extends string> {
  at: Input | "form";
  message: string;
}

/** A form's own sentence for a code, where the server's would not say what to do next. */
export type OwnWords = Partial<Record<ApiErrorCode, string>>;

const plural = (count: number, unit: string) => `${count} ${unit}${count === 1 ? "" : "s"}`;

/** What a 429 says. `seconds` is the server's `Retry-After`. */
export function waitText(seconds: number | null): string {
  if (seconds === null) return "Too many attempts. Wait a moment, then try again.";
  const wait =
    seconds <= 90 ? plural(seconds, "second") : plural(Math.ceil(seconds / 60), "minute");
  return `Too many attempts. Wait ${wait}, then try again.`;
}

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

/** The message for one input, in the form `TextField` takes it. */
export function at<Input extends string>(
  problem: Problem<Input> | null,
  input: Input | "form",
): string | null {
  return problem?.at === input ? problem.message : null;
}

/** What was typed into the field called `name`, exactly. Empty when the form has no such field. */
export function fieldText(data: FormData, name: string): string {
  const value = data.get(name);
  return typeof value === "string" ? value : "";
}

/** The rule for a new password, said under its field before anyone can break it. */
export const newPasswordRule = "At least 10 characters.";

/**
 * What is wrong with a new password that the server would refuse, or `null`. It says what the
 * rule under the field does not: how far off this one is.
 */
export function newPasswordProblem(password: string): string | null {
  // Counted as the server counts: by character, not by UTF-16 unit.
  const length = Array.from(password).length;
  if (length === 0) return "Choose a password.";
  if (length < 10) return `This one has ${length}.`;
  return length > 200 ? `This one has ${length}. Use at most 200.` : null;
}

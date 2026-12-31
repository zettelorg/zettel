import type { WireLimits } from "./types";

/** The limits of the server that only the assistant has, and help with a text. */
export type AssistantLimits = Pick<
  WireLimits,
  Extract<keyof WireLimits, `assistant_${string}` | `help_${string}`>
>;

/**
 * They are apart from `limits.ts`, which every first page loads, because only the panel of the
 * assistant needs them. `tsc` compares them with the server in the same way.
 */
export const assistantLimits = {
  assistant_title_chars: 200,
  assistant_question_chars: 8_000,
  assistant_answer_chars: 200_000,
  assistant_part_chars: 200_000,
  help_text_chars: 20_000,
  help_before_chars: 4_000,
} as const satisfies AssistantLimits;

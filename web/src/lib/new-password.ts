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

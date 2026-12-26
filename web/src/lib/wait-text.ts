const plural = (count: number, unit: string) => `${count} ${unit}${count === 1 ? "" : "s"}`;

/**
 * What to say after a 429: `waitText(error.retryAfter)`. `seconds` is the server's `Retry-After`,
 * or `null` when it sent none. Up to a minute and a half it is said in seconds, beyond that in
 * minutes, rounded up, so nobody is told to wait 600 seconds.
 */
export function waitText(seconds: number | null): string {
  if (seconds === null) return "Too many attempts. Wait a moment, then try again.";
  const wait =
    seconds <= 90 ? plural(seconds, "second") : plural(Math.ceil(seconds / 60), "minute");
  return `Too many attempts. Wait ${wait}, then try again.`;
}

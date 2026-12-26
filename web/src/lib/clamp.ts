/** `value`, or the nearer limit when it is outside them. */
export function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

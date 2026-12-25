export type ClassValue = string | false | null | undefined;

/** Joins class names, dropping the falsy ones. */
export function cx(...values: ClassValue[]): string {
  return values.filter((value) => typeof value === "string" && value !== "").join(" ");
}

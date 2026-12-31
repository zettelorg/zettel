const two = (n: number) => String(n).padStart(2, "0");

/** The day of a moment as a date field and the server write it, `2027-01-31`, in the time zone of the person. */
export const dayHere = (at = new Date()): string =>
  `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`;

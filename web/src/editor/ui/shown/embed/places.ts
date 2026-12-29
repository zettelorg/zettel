/** A tie: the sixth place is a five, and nothing comes after it. */
const TIE = /^\d+\.\d{5}50{24}$/;

/**
 * A number with five places behind the point, as the server writes it (Rust's `{:.5}`), so that
 * both make the same address: of two that are as near, the even one, where `toFixed` takes the
 * larger; and a zero keeps its sign.
 */
export function places(value: number): string {
  const size = Math.abs(value);
  let digits = size.toFixed(5);
  // No number in between is as near to a tie as thirty places are long.
  if (TIE.test(size.toFixed(30)) && Number(digits.at(-1)) % 2 === 1) {
    const even = (BigInt(digits.replace(".", "")) - 1n).toString().padStart(6, "0");
    digits = `${even.slice(0, -5)}.${even.slice(-5)}`;
  }
  return value < 0 || Object.is(value, -0) ? `-${digits}` : digits;
}

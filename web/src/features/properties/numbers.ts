/** What stands beside an amount of money, by its sign, its three letters or its short name. */
const money = new Set([
  ...Intl.supportedValuesOf("currency"),
  "kr",
  "kr.",
  "zł",
  "Kč",
  "Ft",
  "Fr.",
]);
const isMoney = (word: string) => /^\p{Sc}$/u.test(word) || money.has(word);

/** `text` without the currency that it begins or ends with. */
function withoutMoney(text: string): string {
  const [, before = "", rest = ""] = /^([^\d\s.,+-]*)\s*(.*)$/u.exec(text) ?? [];
  const amount = before !== "" && isMoney(before) ? rest : text;
  const [, first = "", after = ""] = /^(.*\d[.,]?)\s*([^\d\s]+)$/u.exec(amount) ?? [];
  return after !== "" && isMoney(after) ? first : amount;
}

/** Digits with a sign between groups of them: three in the last one, and before that three, or two as in India. */
const inGroups = /^\d{1,3}(?:[.,]\d{2,3})*[.,]\d{3}$/;

/** The sign that parts the decimals in digits without white space, or `""` if none of those in it does. */
function decimalIn(digits: string, ofLanguage: string): string {
  const last = Math.max(digits.lastIndexOf(","), digits.lastIndexOf("."));
  const sign = digits.charAt(last);
  const isAlone = digits.indexOf(sign) === last;
  // Of two different signs the last one parts the decimals, whatever the language: "1,234.567".
  if (digits.includes(",") && digits.includes(".")) return isAlone ? sign : "";
  const isGroup = inGroups.test(digits) && !digits.startsWith("0");
  return isAlone && (sign === ofLanguage || !isGroup) ? sign : "";
}

function plainNumber(bare: string, ofLanguage: string): number | null {
  const [, minus = "", digits = "", power = ""] =
    /^([+-]?)([\d.,]+)(e[+-]?\d+)?$/i.exec(bare) ?? [];
  const decimal = decimalIn(digits, ofLanguage);
  const [whole = "", parts = ""] = decimal === "" ? [digits] : digits.split(decimal);
  if (/[.,]/.test(whole) && !inGroups.test(whole)) return null;
  const written = `${minus}${whole.replaceAll(/[.,]/g, "")}.${parts}${power}`;
  if (!/\d/.test(whole + parts)) return null;
  const number = Number(written);
  return Number.isFinite(number) ? number : null;
}

/** The numbers of a language, or of the person's own. */
export function numbersOf(language?: string) {
  const shown = new Intl.NumberFormat(language, { maximumFractionDigits: 15 });
  // Which of the two signs parts the decimals: "2,5" is two and a half in much of the world.
  const decimalSign = shown.format(1.5).includes(",") ? "," : ".";
  /**
   * Reads a number as people write them: with signs between the thousands, a comma or a point before the decimals, a
   * currency or a per cent sign beside it, and less than nothing with a minus of any kind or in brackets. If one sign could mean either,
   * it is read as the language has it. Whatever else has a digit in it is none: "Room 12".
   */
  const read = (text: string): number | null => {
    const written = text.trim().replaceAll("\u2212", "-");
    const [, inside] = /^\(([^()+-]+)\)$/.exec(written) ?? [];
    if (inside !== undefined) {
      const number = read(inside);
      return number === null ? null : 0 - number;
    }
    const [, sign = "", behind = ""] = /^([+-]?)\s*(.*)$/.exec(written) ?? [];
    const amount = withoutMoney(behind.replace(/\s*%$/, "")).replace(
      /(\d)[\s'’](?=\d{3}(?!\d))/gu,
      "$1",
    );
    return plainNumber(`${sign}${amount}`, decimalSign);
  };
  return {
    /** For the eye. */
    show: (number: number): string => shown.format(number),
    /** For a field and for a spreadsheet, without signs between the thousands. `read` gives back the very same number. */
    write: (number: number): string => String(number).replace(".", decimalSign),
    read,
  };
}

export const numbers = numbersOf();

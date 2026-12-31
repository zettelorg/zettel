import { describe, expect, it } from "vitest";

import { random } from "@/test/random";

import { numbersOf } from "./numbers";

const languages = [
  ...["en", "en-IN", "de", "de-AT", "de-CH", "fr", "es", "it", "nl", "pl", "pt-BR", "sv", "ru"],
  ...["tr", "ja", "hi", "ar-EG", "fa", "bn"],
];
/** Those that write other digits, which are shown and are not read. */
const ownDigits = new Set(["ar-EG", "fa", "bn"]);

/** Numbers of every size, and more than once each number of decimals. */
function some(next: () => number): number {
  const digits = Math.floor(next() * 8);
  const size = 10 ** Math.floor(next() * 9);
  const number = Number(((next() - 0.4) * size).toFixed(digits));
  return next() < 0.1 ? next() * 10 ** (next() * 60 - 30) : number;
}

describe.each(languages)("the numbers of %s", (language) => {
  const { write, read } = numbersOf(language);

  it("are read back exactly as they were written", () => {
    const next = random(1);
    for (const number of [0, 0.125, 1.234, -0.001, 1234.567, 123_456, 1e21, 1.5e-7, 1.234e-9])
      expect(read(write(number)), write(number)).toBe(number);
    for (let n = 0; n < 3000; n += 1) {
      const number = some(next);
      expect(read(write(number)), write(number)).toBe(number === 0 ? 0 : number);
    }
  });

  it("have the last of two different signs before the decimals", () => {
    expect(read("1,234.567")).toBe(1234.567);
    expect(read("1.234,567")).toBe(1234.567);
    expect(read("12,34,567.5")).toBe(1_234_567.5);
    expect(read("1.234.567,8")).toBe(1_234_567.8);
  });

  it("are none where the signs are at no place that they could have", () => {
    for (const text of ["1,2,3", "1.234,567,89", "1,,5", ".", ",", "1.2,345.6"])
      expect(read(text), text).toBeNull();
  });
});

it.each(languages.filter((one) => !ownDigits.has(one)))(
  "the numbers of %s are read as they are shown",
  (language) => {
    const { show, read } = numbersOf(language);
    const next = random(2);
    for (let n = 0; n < 3000; n += 1) {
      const number = Number((some(next) % 1e9).toFixed(5));
      expect(read(show(number)), show(number)).toBeCloseTo(number, 9);
    }
  },
);

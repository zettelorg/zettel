import { later, useLater } from "./later";

const drawer = later(() => import("@/ui/shown/formula/Formula"));

/**
 * A formula in a line that is only read. What draws one is a file of its own, which a text without a formula never asks
 * for. Until it has come, and without it, the formula is its source.
 */
export function FormulaText({ source }: { source: string }) {
  const drawn = useLater(drawer);
  return drawn === null ? <code>{source}</code> : <drawn.Formula source={source} />;
}

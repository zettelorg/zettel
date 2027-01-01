/**
 * Properties: what a page has beside its text. The list of them under a title, and the parts that a database is
 * drawn with: how a value looks, how it is typed, and how it gets to the server without being lost.
 */
export { PropertyChooser, freeName, type PropertyChooserProps, type Wanted } from "./chooser";
export { offersOf, nextIn } from "./choices";
export type { Onward } from "./editing";
export { dayText, daysText, namesIn, plainText, valueText } from "./format";
export { hasOptions, kinds, newKinds } from "./kinds";
export { PageProperties } from "./lazy";
export type { PagePropertiesProps } from "./page-properties";
export { Living } from "./living";
export { numbers } from "./numbers";
export { pageNamesQuery, pagePropertiesQuery, propertiesQuery } from "./queries";
export { readTitle, readValue, type Known, type Read } from "./read";
export {
  chosenIn,
  makeOption,
  namedThing,
  useKnown,
  usePeopleToName,
  useSource,
  valueOf,
} from "./sources";
export { TextEditor } from "./text-editor";
export { useCellEditing } from "./use-cell-editing";
export { UnsavedValues } from "./unsaved";
export { ValueEditor } from "./value-editor";
export { TickMark, ValueView } from "./value-view";
export {
  cellIn,
  cellOf,
  TITLE,
  type CellAt,
  type Change,
  type ColumnId,
  type RowPlan,
  type Unsaved,
} from "./change";
export { ValueWrites } from "./writes";

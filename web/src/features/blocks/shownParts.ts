/**
 * What draws a diagram and frames HTML where a text is only read. It is fetched when a text first
 * has such a block. Only `written.tsx` asks for this file: whatever else imported it, or one of the
 * files behind it, would have every reader fetch it.
 */
export { SetFormula } from "./set-formula";
export { Framed } from "./framed";
export { Drawn } from "./picture";

// Nobody takes these two from here. A diagram that is made large is shown in a dialog, and the file
// of the dialog has the first of these icons in it, the file of what opens it the second: every
// page that had a dialog so far also had both. A public page has the dialog and neither icon, so
// the bundler would cut each of them into a file of its own, and the name of every such file is in
// the first file that everybody loads. Named here, they stay where they are.
//
// Do not tidy this away: that first file is a few bytes below its cap (`web/scripts/bundle-size.ts`),
// and without this line `mise run check:bundle` fails.
export { Check, Copy } from "lucide-react";

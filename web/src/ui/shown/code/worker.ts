import { serve } from "../worker/serve";

import { answer } from "./answer";

/**
 * The worker that reads code for a page that only shows it: the page of a public link, an older
 * version. The page's thread sends the code and gets its pieces, one block at a time (`colours.ts`).
 */
serve(answer);

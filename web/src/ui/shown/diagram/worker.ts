import { serve } from "../worker/serve";

import { answer } from "./answer";

/**
 * The worker that draws diagrams. The page's thread only sends a source and gets a picture or the
 * reason why there is none, one source at a time (`drawer.ts`).
 */
serve(answer);

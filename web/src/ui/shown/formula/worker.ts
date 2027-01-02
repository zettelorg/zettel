import { serve } from "../worker/serve";

import { answer } from "./answer";

/** The worker that reads formulas, one at a time (`formulas.ts`). */
serve(answer);

import { devices, test } from "@playwright/test";

import { formulaFirst } from "./formulas-first.ts";
import { formulasInReach } from "./formulas-reach.ts";

test.use(devices["Desktop Firefox"]);

formulasInReach();
formulaFirst();

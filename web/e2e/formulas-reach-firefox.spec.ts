import { devices, test } from "@playwright/test";

import { formulasInReach } from "./formulas-reach.ts";

test.use(devices["Desktop Firefox"]);

formulasInReach();

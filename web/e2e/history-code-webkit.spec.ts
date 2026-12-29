import { devices, test } from "@playwright/test";

import { compares } from "./history-code.ts";

test.use(devices["Desktop Safari"]);

compares();

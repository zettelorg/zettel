import { devices, test } from "@playwright/test";

import { viewStays } from "./view-stays.ts";

test.use(devices["Desktop Firefox"]);

viewStays();

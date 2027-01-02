import { devices, test } from "@playwright/test";

import { firstPlaces } from "./first-place.ts";

test.use(devices["Desktop Firefox"]);

firstPlaces();

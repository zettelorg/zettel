import { devices, test } from "@playwright/test";

import { framed } from "./public-links-shown.ts";

test.use(devices["Desktop Firefox"]);

framed();

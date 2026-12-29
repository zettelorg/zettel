import { devices, test } from "@playwright/test";

import { reads } from "./public-links-code.ts";
import { framed } from "./public-links-shown.ts";

test.use(devices["Desktop Firefox"]);

framed();
reads();

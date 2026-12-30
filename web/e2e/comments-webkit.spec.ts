import { devices, test } from "@playwright/test";

import { comments } from "./comments.ts";

test.use(devices["Desktop Safari"]);

comments();

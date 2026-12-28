import { devices, test } from "@playwright/test";

import { walls } from "./embeds-walls.ts";

test.use(devices["Desktop Firefox"]);

walls();

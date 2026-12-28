import { devices, test } from "@playwright/test";

import { keysAndHistory } from "./embeds-keys.ts";
import { walls } from "./embeds-walls.ts";

test.use(devices["Desktop Firefox"]);

walls();
keysAndHistory();

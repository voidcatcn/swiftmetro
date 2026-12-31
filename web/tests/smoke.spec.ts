import { expect, test } from "@playwright/test";

test("generates a map, settles the town, and surveys an area", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(`console: ${message.text()}`);
    }
  });

  await page.goto("/");
  await expect(page.locator("#main-menu")).toBeVisible();
  await page.locator("#menu-new-game-button").click();
  await expect(page.locator("#new-game-modal")).toBeVisible();
  await page.locator("#seed-input").fill("20261231");
  await page.getByRole("button", { name: "生成地图并开始" }).click();
  await expect(page.locator("#new-game-modal")).toBeHidden({ timeout: 30_000 });
  await expect(page.locator("#stat-money")).not.toHaveText("—");

  await page.locator(".candidate").first().click();
  await expect(page.locator("#settlement-panel h2")).not.toHaveText("选择初始聚落");

  await page.locator('.tool[data-tool="survey"]').click();
  const canvas = page.locator("#canvas-host canvas");
  const box = await canvas.boundingBox();
  expect(box).not.toBeNull();
  if (!box) {
    return;
  }
  const x = box.x + box.width * 0.47;
  const y = box.y + box.height * 0.5;
  await page.mouse.move(x, y);
  await expect(page.locator("#survey-quote")).toContainText("¥");
  await page.mouse.click(x, y);
  await expect(page.locator("#stat-survey")).not.toHaveText("0.0%");

  await page.locator('#view-controls button[data-view="geology"]').click();
  await page.locator('.tool[data-tool="inspect"]').click();
  await expect(page.locator('.tool[data-tool="inspect"]')).toHaveClass(/active/);
  await expect(page.locator('.tool[data-tool="inspect"]')).toHaveCSS(
    "background-color",
    "rgb(23, 37, 44)",
  );
  await page.mouse.move(x + 15, y + 12);
  await expect(page.locator("#cell-info")).toContainText("网格");

  await page.screenshot({ path: "test-results/stage1-geology.png", fullPage: true });
  expect(errors).toEqual([]);
});


test("builds a station, surveys geology, and draws a curved track", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(`console: ${message.text()}`);
    }
  });

  await page.goto("/");
  await expect(page.locator("#main-menu")).toBeVisible();
  await page.locator("#menu-new-game-button").click();
  await page.locator("#new-game-modal").waitFor({ state: "visible" });
  await page.locator("#seed-input").fill("20261231");
  await page.getByRole("button", { name: "生成地图并开始" }).click();
  await expect(page.locator("#new-game-modal")).toBeHidden({ timeout: 30_000 });

  const firstCandidate = page.locator(".candidate").first();
  const worldX = Number(await firstCandidate.getAttribute("data-world-x"));
  const worldY = Number(await firstCandidate.getAttribute("data-world-y"));
  await firstCandidate.click();

  const viewport = page.viewportSize();
  expect(viewport).not.toBeNull();
  const width = viewport?.width ?? 1440;
  const height = viewport?.height ?? 900;
  const left = 88;
  const right = 332;
  const top = 96;
  const bottom = 56;
  const availableWidth = width - left - right;
  const availableHeight = height - top - bottom;
  const mapSize = 12800;
  const scale = Math.min(availableWidth / mapSize, availableHeight / mapSize);
  const originX = left + (availableWidth - mapSize * scale) / 2;
  const originY = top + (availableHeight - mapSize * scale) / 2;
  const toScreen = (x: number, y: number) => ({
    x: originX + x * scale,
    y: originY + y * scale,
  });

  const stationPoint = toScreen(worldX, worldY);
  await page.mouse.move(stationPoint.x, stationPoint.y);
  await expect(page.locator("#station-quote")).toContainText("点击地图立即建成");
  await expect(page.locator("#station-quote")).not.toHaveClass(/bad/);
  await page.mouse.click(stationPoint.x, stationPoint.y);
  await expect(page.locator("#status-message")).toContainText("车站");

  await page.locator('.tool[data-tool="survey"]').click();
  await page.locator("#survey-radius").fill("2500");
  await page.mouse.move(stationPoint.x, stationPoint.y);
  await page.waitForTimeout(140);
  await page.mouse.click(stationPoint.x, stationPoint.y);
  await expect(page.locator("#stat-survey")).not.toHaveText("0.0%");

  await page.locator('.tool[data-tool="track"]').click();
  await page.mouse.click(stationPoint.x, stationPoint.y);
  await expect(page.locator("#node-heading-box")).toBeVisible();

  const directions = [
    [1, 0],
    [0.707, 0.707],
    [0, 1],
    [-0.707, 0.707],
    [-1, 0],
    [-0.707, -0.707],
    [0, -1],
    [0.707, -0.707],
  ];
  let built = false;
  let builtTarget: { x: number; y: number } | null = null;
  for (const distance of [520, 760, 940]) {
    for (const [dx, dy] of directions) {
      const tx = worldX + dx * distance;
      const ty = worldY + dy * distance;
      if (tx < 450 || ty < 450 || tx > mapSize - 450 || ty > mapSize - 450) {
        continue;
      }
      const target = toScreen(tx, ty);
      await page.mouse.move(target.x, target.y);
      await page.waitForTimeout(150);
      const quoteText = (await page.locator("#track-quote").textContent()) ?? "";
      const classes = (await page.locator("#track-quote").getAttribute("class")) ?? "";
      if (quoteText.includes("km") && !classes.includes("bad")) {
        await page.mouse.click(target.x, target.y);
        built = true;
        builtTarget = target;
        break;
      }
    }
    if (built) {
      break;
    }
  }
  expect(built).toBe(true);
  await expect(page.locator("#status-message")).toContainText("轨道建成");

  await page.locator('.tool[data-tool="pan"]').click();
  await expect(page.locator("#settlement-panel")).toBeVisible();
  await expect(page.locator("#candidate-list")).toContainText("1车站");
  await page.screenshot({ path: "test-results/stage2-construction.png", fullPage: true });
  expect(builtTarget).not.toBeNull();
  if (builtTarget) {
    await page.keyboard.press("b");
    await page.mouse.click(
      (stationPoint.x + builtTarget.x) / 2,
      (stationPoint.y + builtTarget.y) / 2,
    );
    await expect(page.locator("#status-message")).toContainText("已拆除");
  }
  expect(errors).toEqual([]);
});

test("creates a line, assigns 8A trains, and carries passengers", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(`console: ${message.text()}`);
    }
  });

  await page.goto("/");
  await expect(page.locator("#main-menu")).toBeVisible();
  await page.locator("#menu-new-game-button").click();
  await page.locator("#new-game-modal").waitFor({ state: "visible" });
  await page.locator("#seed-input").fill("20261231");
  await page.locator('input[name="budget"][value="unlimited"]').check();
  await page.getByRole("button", { name: "生成地图并开始" }).click();
  await expect(page.locator("#new-game-modal")).toBeHidden({ timeout: 30_000 });

  const firstCandidate = page.locator(".candidate").first();
  const worldX = Number(await firstCandidate.getAttribute("data-world-x"));
  const worldY = Number(await firstCandidate.getAttribute("data-world-y"));
  await firstCandidate.click();

  const viewport = page.viewportSize();
  const width = viewport?.width ?? 1440;
  const height = viewport?.height ?? 900;
  const left = 88;
  const right = 332;
  const top = 96;
  const bottom = 56;
  const availableWidth = width - left - right;
  const availableHeight = height - top - bottom;
  const mapSize = 12800;
  const scale = Math.min(availableWidth / mapSize, availableHeight / mapSize);
  const originX = left + (availableWidth - mapSize * scale) / 2;
  const originY = top + (availableHeight - mapSize * scale) / 2;
  const toScreen = (x: number, y: number) => ({
    x: originX + x * scale,
    y: originY + y * scale,
  });

  await page.locator("#station-platform-length").selectOption("8");
  const firstPoint = toScreen(worldX, worldY);
  await page.mouse.move(firstPoint.x, firstPoint.y);
  await page.waitForTimeout(130);
  await page.mouse.click(firstPoint.x, firstPoint.y);
  await expect(page.locator("#status-message")).toContainText("车站");

  await page.mouse.click(firstPoint.x, firstPoint.y);
  await expect(page.locator("#station-selection")).toBeVisible();
  await page.locator("#station-template").selectOption("twinIsland4");
  await page.locator("#station-line-capacity").fill("6");
  await page.waitForTimeout(150);
  await expect(page.locator("#station-quote")).not.toHaveClass(/bad/);
  await page.locator("#apply-station-upgrade").click();
  await expect(page.locator("#status-message")).toContainText("升级");
  await page.locator("#cancel-station-selection").click();

  await page.locator('.tool[data-tool="survey"]').click();
  await page.locator("#survey-radius").fill("2500");
  await page.mouse.move(firstPoint.x, firstPoint.y);
  await page.waitForTimeout(130);
  await page.mouse.click(firstPoint.x, firstPoint.y);
  await expect(page.locator("#stat-survey")).not.toHaveText("0.0%");

  const directions = [
    [1, 0],
    [0.707, 0.707],
    [0, 1],
    [-0.707, 0.707],
    [-1, 0],
    [-0.707, -0.707],
    [0, -1],
    [0.707, -0.707],
  ];
  let secondWorld: { x: number; y: number } | null = null;
  for (const distance of [460, 660, 860, 1060]) {
    for (const [dx, dy] of directions) {
      const tx = worldX + dx * distance;
      const ty = worldY + dy * distance;
      if (tx < 400 || ty < 400 || tx > mapSize - 400 || ty > mapSize - 400) {
        continue;
      }
      const target = toScreen(tx, ty);
      await page.locator('.tool[data-tool="station"]').click();
      await page.mouse.move(target.x, target.y);
      await page.waitForTimeout(120);
      const stationClasses = (await page.locator("#station-quote").getAttribute("class")) ?? "";
      if (stationClasses.includes("bad")) {
        continue;
      }
      await page.mouse.click(target.x, target.y);
      await page.waitForTimeout(80);

      await page.locator('.tool[data-tool="track"]').click();
      await page.locator('#track-modes button[data-mode="ground"]').click();
      await page.mouse.click(firstPoint.x, firstPoint.y);
      await page.mouse.move(target.x, target.y);
      await page.waitForTimeout(150);
      const quoteText = (await page.locator("#track-quote").textContent()) ?? "";
      const quoteClasses = (await page.locator("#track-quote").getAttribute("class")) ?? "";
      if (quoteText.includes("km") && !quoteClasses.includes("bad")) {
        await page.mouse.click(target.x, target.y);
        secondWorld = { x: tx, y: ty };
        break;
      }
      await page.keyboard.press("Escape");
    }
    if (secondWorld) {
      break;
    }
  }
  expect(secondWorld).not.toBeNull();
  if (!secondWorld) {
    return;
  }
  await expect(page.locator("#track-angle-box")).toBeVisible();
  await expect(page.locator("#track-angle-options button")).toHaveCount(8);
  await page.keyboard.press("Escape");
  const secondPoint = toScreen(secondWorld.x, secondWorld.y);

  await page.locator('.tool[data-tool="inspect"]').click();
  await page.mouse.click(
    (firstPoint.x + secondPoint.x) / 2,
    (firstPoint.y + secondPoint.y) / 2,
  );
  await expect(page.locator("#edge-controls")).toBeVisible();
  await page.locator("#edge-direction").selectOption("forward");
  await page.locator("#edge-priority").selectOption("3");
  await expect(page.locator("#edge-direction")).toHaveValue("forward");

  await page.locator('.tool[data-tool="line"]').click();
  await expect(page.locator("#line-editor")).toBeVisible();
  await page.mouse.click(firstPoint.x, firstPoint.y);
  await page.mouse.click(secondPoint.x, secondPoint.y);
  await expect(page.locator("#line-waypoint-list")).toContainText("车站");

  await page.locator("#line-composition").selectOption("8A");
  await page.locator("#line-train-count").fill("2");
  await page.locator("#apply-line-service").click();
  await expect(page.locator("#line-service-quote")).toContainText("8A × 2 列");
  await expect(page.locator("#platform-assignment-list .platform-row")).toHaveCount(2);

  await page.locator('#speed-controls button[data-speed="8"]').click();
  await expect(page.locator("#stat-operations")).toContainText("2 车");
  await expect(page.locator("#status-message")).toContainText("完成", { timeout: 20_000 });
  await page.locator('#speed-controls button[data-speed="0"]').click();
  await page.screenshot({ path: "test-results/stage3-operations.png", fullPage: true });
  expect(errors).toEqual([]);
});



test("saves to IndexedDB, reloads the city, and accepts shared seed configurations", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(`console: ${message.text()}`);
    }
  });

  await page.goto("/");
  await expect(page.locator("#main-menu")).toBeVisible();
  await page.locator("#menu-new-game-button").click();
  await page.locator("#new-game-modal").waitFor({ state: "visible" });
  await page.locator("#seed-input").fill("20261231");
  await page.getByRole("button", { name: "生成地图并开始" }).click();
  await expect(page.locator("#new-game-modal")).toBeHidden({ timeout: 30_000 });
  const firstCandidate = page.locator(".candidate").first();
  const savedX = await firstCandidate.getAttribute("data-world-x");
  await firstCandidate.click();

  await page.locator("#save-button").click();
  await expect(page.locator("#save-modal")).toBeVisible();
  await page.locator("#current-save-name").fill("存档测试");
  await page.locator("#quick-save-button").click();
  await expect(page.locator("#save-list")).toContainText("存档测试");
  await page.screenshot({ path: "test-results/stage4-save-modal.png", fullPage: true });
  await page.locator("#close-save-modal").click();
  await expect(page.locator("#save-modal")).toBeHidden();

  await page.reload();
  await expect(page.locator("#main-menu")).toBeVisible();
  await expect(page.locator("#continue-game-button")).toBeEnabled();
  await expect(page.locator("#continue-save-label")).toContainText("存档测试");
  await expect(page.locator("#menu-load-game-button")).toBeVisible();
  await page.locator("#continue-game-button").click();
  await expect(page.locator("#main-menu")).toBeHidden();
  await expect(page.locator("#toast")).toContainText("已读取存档");
  await expect(page.locator("#stat-money")).not.toHaveText("—");
  await page.locator('.tool[data-tool="pan"]').click();
  await expect(page.locator("#settlement-panel")).toBeVisible();
  await expect(page.locator("#settlement-panel h2")).not.toHaveText("选择初始聚落");

  await page.locator("#main-menu-button").click();
  await expect(page.locator("#main-menu")).toBeVisible();
  await expect(page.locator("#continue-game-button")).toBeEnabled();
  await expect(page.locator("#continue-save-label")).toContainText("存档测试");
  await page.locator("#continue-game-button").click();
  await expect(page.locator("#main-menu")).toBeHidden();

  await page.locator("#new-game-button").click();
  await page.locator("#share-code-input").fill(
    JSON.stringify({
      seed: 424242,
      mapKey: "local",
      budgetMode: "unlimited",
      goalKey: "commuter-network",
    }),
  );
  await page.locator("#apply-share-code").click();
  await expect(page.locator("#seed-input")).toHaveValue("424242");
  await expect(page.locator('input[name="budget"][value="unlimited"]')).toBeChecked();
  await expect(page.locator("#goal-select")).toHaveValue("commuter-network");
  expect(savedX).not.toBeNull();
  expect(errors).toEqual([]);
});





test("supports city-builder shortcuts and varied candidate populations", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(`pageerror: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") {
      errors.push(`console: ${message.text()}`);
    }
  });

  await page.goto("/");
  await expect(page.locator("#main-menu")).toBeVisible();
  await expect(page.locator("#continue-game-button")).toBeDisabled();
  await page.locator("#menu-new-game-button").click();
  await expect(page.locator("#new-game-modal")).toBeVisible();
  await page.getByRole("button", { name: "生成地图并开始" }).click();
  await expect(page.locator("#new-game-modal")).toBeHidden({ timeout: 30_000 });

  const populationTexts = await page.locator(".candidate small").allTextContents();
  expect(populationTexts.every((text) => text.includes("预计"))).toBe(true);
  const populations = populationTexts
    .map((text) => text.match(/预计\s*([\d,]+)\s*人/)?.[1])
    .filter((value): value is string => Boolean(value));
  expect(new Set(populations).size).toBeGreaterThan(1);

  await page.locator(".candidate").first().click();
  const before = {
    x: Number(await page.locator("#canvas-host").getAttribute("data-camera-x")),
    y: Number(await page.locator("#canvas-host").getAttribute("data-camera-y")),
  };
  await page.keyboard.down("w");
  await page.waitForTimeout(220);
  await page.keyboard.up("w");
  await expect
    .poll(async () => Number(await page.locator("#canvas-host").getAttribute("data-camera-y")))
    .not.toBe(before.y);
  await page.keyboard.down("d");
  await page.waitForTimeout(220);
  await page.keyboard.up("d");
  await expect
    .poll(async () => Number(await page.locator("#canvas-host").getAttribute("data-camera-x")))
    .not.toBe(before.x);

  await page.keyboard.press("Space");
  await expect(page.locator('#speed-controls button[data-speed="1"]')).toHaveClass(/active/);
  await page.keyboard.press("Space");
  await expect(page.locator('#speed-controls button[data-speed="0"]')).toHaveClass(/active/);
  await page.keyboard.press("3");
  await expect(page.locator('#speed-controls button[data-speed="4"]')).toHaveClass(/active/);
  await page.keyboard.press("4");
  await expect(page.locator('#speed-controls button[data-speed="8"]')).toHaveClass(/active/);
  await page.keyboard.press("Space");
  await page.keyboard.press("b");
  await expect(page.locator('.tool[data-tool="demolish"]')).toHaveClass(/active/);
  await page.keyboard.press("Escape");
  await expect(page.locator('.tool[data-tool="inspect"]')).toHaveClass(/active/);

  expect(errors).toEqual([]);
});

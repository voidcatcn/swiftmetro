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
  await expect(page.locator("#candidate-list")).toContainText("1轨道段");
  await page.screenshot({ path: "test-results/stage2-construction.png", fullPage: true });
  expect(errors).toEqual([]);
});

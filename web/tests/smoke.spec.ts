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


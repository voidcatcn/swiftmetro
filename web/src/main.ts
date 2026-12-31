import "./styles.css";
import init, {
  game_rules_json,
  SwiftMetroGame,
  swiftmetro_version,
} from "./wasm/swiftmetro_wasm.js";
import { Application, Container, Graphics, Sprite, Text, Texture } from "pixi.js";

type MapKey = "local" | "metro";
type BudgetMode = "budget" | "unlimited";
type ToolMode = "settle" | "survey" | "inspect" | "pan";
type ViewMode = "surface" | "geology";

interface RulesConfig {
  mapPresets: Record<MapKey, { label: string; widthMeters: number; gridSize: number; cellMeters: number }>;
  goals: Record<string, { label: string; objectives: unknown[] }>;
}

interface SiteCandidate {
  id: number;
  xM: number;
  yM: number;
  score: number;
  label: string;
}

interface SettlementState {
  siteId: number;
  label: string;
  xM: number;
  yM: number;
  foundedDay: number;
}

interface ObjectiveProgress {
  type: string;
  target: number;
  comparison: string;
  current: number;
  completed: boolean;
}

interface GameSnapshot {
  version: number;
  seed: number;
  mapKey: MapKey;
  mapLabel: string;
  widthMeters: number;
  gridSize: number;
  cellMeters: number;
  budgetMode: BudgetMode;
  fundsUnlimited: boolean;
  money: number;
  goal: {
    key: string;
    label: string;
    objectives: ObjectiveProgress[];
    completed: boolean;
  };
  timeMs: number;
  gameHour: number;
  gameDay: number;
  gameMonth: number;
  settlement: SettlementState | null;
  candidates: SiteCandidate[];
  survey: { surveyedCells: number; totalCells: number; coverage: number };
  stats: {
    population: number;
    jobs: number;
    buildings: number;
    completedTrips: number;
    averageWaitSeconds: number;
    hospitalCoverage: number;
    activePassengers: number;
    stations: number;
    lines: number;
    trains: number;
  };
  revision: number;
  lastEvent: string | null;
}

interface SurveyQuote {
  xM: number;
  yM: number;
  radiusM: number;
  cost: number;
  newCells: number;
  affordable: boolean;
  reason: string | null;
}

interface StratumInfo {
  layer: number;
  rockId: string;
  rockName: string;
  hardness: number;
  stability: number;
  waterRisk: number;
}

interface ProbeCell {
  cellX: number;
  cellY: number;
  xMeters: number;
  yMeters: number;
  elevationMeters: number;
  water: string;
  surface: string;
  surveyed: boolean;
  geologyView: boolean;
  strata?: StratumInfo[];
  tunnelable?: boolean;
  tunnelRock?: string | null;
}

const byId = <T extends HTMLElement>(id: string): T => {
  const element = document.getElementById(id);
  if (!element) {
    throw new Error(`缺少页面元素 #${id}`);
  }
  return element as T;
};

const canvasHost = byId<HTMLDivElement>("canvas-host");
const modal = byId<HTMLDivElement>("new-game-modal");
const newGameForm = byId<HTMLFormElement>("new-game-form");
const seedInput = byId<HTMLInputElement>("seed-input");
const goalSelect = byId<HTMLSelectElement>("goal-select");
const startButton = newGameForm.querySelector<HTMLButtonElement>(".start-button")!;
const candidateList = byId<HTMLDivElement>("candidate-list");
const settlementPanel = byId<HTMLElement>("settlement-panel");
const surveyPanel = byId<HTMLElement>("survey-panel");
const inspectPanel = byId<HTMLElement>("inspect-panel");
const surveyRadiusInput = byId<HTMLInputElement>("survey-radius");
const surveyRadiusLabel = byId<HTMLElement>("survey-radius-label");
const surveyQuoteCard = byId<HTMLDivElement>("survey-quote");
const cellInfo = byId<HTMLDivElement>("cell-info");
const statusMessage = byId<HTMLSpanElement>("status-message");
const statusCoordinates = byId<HTMLSpanElement>("status-coordinates");
const statMoney = byId<HTMLElement>("stat-money");
const statDate = byId<HTMLElement>("stat-date");
const statSurvey = byId<HTMLElement>("stat-survey");
const toast = byId<HTMLDivElement>("toast");

let rules: RulesConfig;
let game: SwiftMetroGame | null = null;
let snapshot: GameSnapshot | null = null;
let surfacePixels: Uint8Array | null = null;
let geologyPixels: Uint8Array | null = null;
let viewMode: ViewMode = "surface";
let activeTool: ToolMode = "settle";
let simulationSpeed = 0;
let surveyRadiusM = Number(surveyRadiusInput.value);
let currentQuote: SurveyQuote | null = null;
let currentProbe: ProbeCell | null = null;
let hoverWorld: { x: number; y: number } | null = null;
let lastQuoteAt = 0;
let lastProbeAt = 0;
let lastSnapshotAt = 0;
let lastFrameAt = performance.now();
let lastRevision = -1;
let toastTimer = 0;

let app: Application;
let worldLayer: Container;
let terrainLayer: Container;
let overlayLayer: Container;
let overlayGraphics: Graphics;
let mapSprite: Sprite | null = null;
let panState: { pointerId: number; startX: number; startY: number; originX: number; originY: number } | null = null;

const camera = {
  x: 0,
  y: 0,
  scale: 1,
  baseScale: 1,
  zoom: 1,
};

function errorMessage(error: unknown): string {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
}

function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#039;");
}

function showToast(message: string, kind: "info" | "error" = "info"): void {
  window.clearTimeout(toastTimer);
  toast.textContent = message;
  toast.classList.toggle("error", kind === "error");
  toast.classList.add("show");
  toastTimer = window.setTimeout(() => toast.classList.remove("show"), 3200);
}

function formatMoney(value: number, unlimited: boolean): string {
  if (unlimited) {
    return "∞";
  }
  if (Math.abs(value) >= 1_000_000) {
    return `¥${(value / 1_000_000).toFixed(1)}M`;
  }
  if (Math.abs(value) >= 1_000) {
    return `¥${(value / 1_000).toFixed(0)}K`;
  }
  return `¥${Math.round(value)}`;
}

function formatSurveyCost(value: number): string {
  if (value >= 1_000_000) {
    return `¥${(value / 1_000_000).toFixed(2)}M`;
  }
  return `¥${Math.round(value / 1000)}K`;
}

let overlayLabels: Container;

function updateHud(): void {
  if (!snapshot) {
    return;
  }
  statMoney.textContent = formatMoney(snapshot.money, snapshot.fundsUnlimited);
  const dayWithinMonth = snapshot.gameDay % 30;
  const month = Math.floor(snapshot.gameDay / 30) + 1;
  statDate.textContent = `${month}月${dayWithinMonth + 1}日 ${String(snapshot.gameHour).padStart(2, "0")}:00`;
  statSurvey.textContent = `${(snapshot.survey.coverage * 100).toFixed(1)}%`;
  statusMessage.textContent = snapshot.lastEvent ?? "地图已就绪";
  surveyRadiusLabel.textContent = `${surveyRadiusM} m`;
}

function refreshSnapshot(force = false): void {
  if (!game) {
    return;
  }
  snapshot = JSON.parse(game.snapshot_json()) as GameSnapshot;
  updateHud();
  if (force || snapshot.revision !== lastRevision) {
    lastRevision = snapshot.revision;
    renderInfoPanels();
    redrawOverlay();
  }
}

function renderInfoPanels(): void {
  if (!snapshot) {
    return;
  }
  const showSurvey = activeTool === "survey";
  const showInspect = activeTool === "inspect";
  surveyPanel.hidden = !showSurvey;
  inspectPanel.hidden = !showInspect;
  settlementPanel.hidden = showSurvey || showInspect;

  if (showSurvey) {
    updateSurveyQuoteCard();
  } else if (showInspect) {
    renderCellInfo(currentProbe);
  } else if (snapshot.settlement) {
    renderSettlementSummary(snapshot.settlement);
  } else {
    renderCandidateList(snapshot.candidates);
  }
}

function renderCandidateList(candidates: SiteCandidate[]): void {
  const heading = settlementPanel.querySelector<HTMLHeadingElement>("h2");
  const description = settlementPanel.querySelector<HTMLParagraphElement>(".muted");
  if (heading) {
    heading.textContent = "选择初始聚落";
  }
  if (description) {
    description.textContent = "地形与种子已生成。点击地图上的候选标记，或从下方列表选择。";
  }
  candidateList.replaceChildren();
  for (const [index, candidate] of candidates.entries()) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "candidate";
    button.innerHTML = `
      <span class="candidate-number">${index + 1}</span>
      <span>
        <strong>${escapeHtml(candidate.label)}</strong>
        <small>${(candidate.xM / 1000).toFixed(1)} km · ${(candidate.yM / 1000).toFixed(1)} km</small>
      </span>
      <span class="candidate-score">${Math.round(candidate.score * 100)}</span>
    `;
    button.addEventListener("click", () => applySettlement(candidate.id));
    candidateList.append(button);
  }
}

function renderSettlementSummary(settlement: SettlementState): void {
  const heading = settlementPanel.querySelector<HTMLHeadingElement>("h2");
  const description = settlementPanel.querySelector<HTMLParagraphElement>(".muted");
  if (heading) {
    heading.textContent = settlement.label;
  }
  if (description) {
    description.textContent = "初始聚落已建立。后续城市将主要由地铁可达性驱动生长。";
  }
  const objectives = snapshot?.goal.objectives ?? [];
  const goalsHtml = objectives.length
    ? objectives
        .map(
          (objective) => `
            <div class="cell-row">
              <span>${escapeHtml(objectiveLabel(objective.type))}</span>
              <strong>${formatObjective(objective)}</strong>
            </div>`,
        )
        .join("")
    : `<p class="hint">当前为纯沙盒，没有强制目标。</p>`;
  candidateList.innerHTML = `
    <div class="quote-card">
      <span>聚落坐标</span>
      <strong>${(settlement.xM / 1000).toFixed(1)} km · ${(settlement.yM / 1000).toFixed(1)} km</strong>
    </div>
    <div class="cell-info">${goalsHtml}</div>
    <p class="hint">下一步：切换到“探测”查看地下岩层，或等待后续建设阶段的轨道与站点工具。</p>
  `;
}

function objectiveLabel(kind: string): string {
  const labels: Record<string, string> = {
    servedPopulation: "服务人口",
    hospitalCoverage: "医院覆盖率",
    completedTrips: "完成出行",
    averageWaitSeconds: "平均候车",
  };
  return labels[kind] ?? kind;
}

function formatObjective(objective: ObjectiveProgress): string {
  if (objective.type === "hospitalCoverage") {
    return `${Math.round(objective.current * 100)}% / ${Math.round(objective.target * 100)}%`;
  }
  if (objective.type === "averageWaitSeconds") {
    return `${Math.round(objective.current)}s / ≤${Math.round(objective.target)}s`;
  }
  return `${Math.round(objective.current)} / ${Math.round(objective.target)}`;
}

function updateSurveyQuoteCard(): void {
  if (!currentQuote) {
    surveyQuoteCard.classList.remove("bad");
    surveyQuoteCard.innerHTML = `<span>将鼠标移到地图上预览费用</span>`;
    return;
  }
  const bad = !currentQuote.affordable || currentQuote.newCells === 0;
  surveyQuoteCard.classList.toggle("bad", bad);
  const status = currentQuote.reason ?? "点击地图完成探测";
  surveyQuoteCard.innerHTML = `
    <span>半径 ${currentQuote.radiusM} m · 新揭示 ${currentQuote.newCells} 格</span>
    <strong>${formatSurveyCost(currentQuote.cost)}</strong>
    <span>${escapeHtml(status)}</span>
  `;
}

function renderCellInfo(probe: ProbeCell | null): void {
  if (!probe) {
    cellInfo.innerHTML = `<p class="muted">移动鼠标查看所在网格。</p>`;
    return;
  }
  const surfaceLabels: Record<string, string> = {
    soil: "土壤",
    sand: "沙地",
    exposedRock: "裸岩",
    mountain: "山体",
    water: "水面",
  };
  const waterLabels: Record<string, string> = {
    none: "无地表水",
    sea: "海",
    lake: "湖",
    river: "河",
  };
  let html = `
    <div class="cell-row"><span>网格</span><strong>${probe.cellX}, ${probe.cellY}</strong></div>
    <div class="cell-row"><span>坐标</span><strong>${(probe.xMeters / 1000).toFixed(2)}, ${(probe.yMeters / 1000).toFixed(2)} km</strong></div>
    <div class="cell-row"><span>相对高程</span><strong>${Math.round(probe.elevationMeters)} m</strong></div>
    <div class="cell-row"><span>地表</span><strong>${surfaceLabels[probe.surface] ?? probe.surface}</strong></div>
    <div class="cell-row"><span>水体</span><strong>${waterLabels[probe.water] ?? probe.water}</strong></div>
  `;
  if (probe.geologyView && !probe.surveyed) {
    html += `<p class="hint">该网格尚未探测。切换到“探测”工具揭示地下剖面。</p>`;
  }
  if (probe.strata?.length) {
    html += `<div class="strata-list">`;
    for (const layer of probe.strata) {
      html += `
        <div class="stratum">
          <strong><span>${layer.layer === 0 ? "表层" : `第 ${layer.layer + 1} 层`} · ${escapeHtml(layer.rockName)}</span><span>${Math.round(layer.stability * 100)}%</span></strong>
          <small>硬度 ${Math.round(layer.hardness * 100)} · 地下水风险 ${Math.round(layer.waterRisk * 100)}</small>
        </div>
      `;
    }
    html += `</div>`;
    html += `<p class="hint">${probe.tunnelable ? `自动纵断面可选用：${escapeHtml(probe.tunnelRock ?? "可挖岩层")}` : "未发现满足首版隧道门槛的岩层"}</p>`;
  }
  cellInfo.innerHTML = html;
}

function redrawOverlay(): void {
  if (!overlayGraphics || !snapshot) {
    return;
  }
  overlayGraphics.clear();
  overlayLabels.removeChildren().forEach((child) => child.destroy());

  if (!snapshot.settlement) {
    for (const [index, candidate] of snapshot.candidates.entries()) {
      const hovered =
        hoverWorld !== null && Math.hypot(hoverWorld.x - candidate.xM, hoverWorld.y - candidate.yM) < 420;
      overlayGraphics
        .circle(candidate.xM, candidate.yM, hovered ? 235 : 185)
        .fill({ color: hovered ? 0xfff8ed : 0xf6f0df, alpha: 0.96 })
        .stroke({ width: hovered ? 58 : 44, color: 0xe2553f, alpha: 0.96 });
      overlayGraphics
        .circle(candidate.xM, candidate.yM, 54)
        .fill({ color: 0xe2553f, alpha: 0.95 });
      const label = new Text({
        text: String(index + 1),
        style: {
          fontFamily: "Segoe UI, sans-serif",
          fontSize: 155,
          fontWeight: "800",
          fill: 0xffffff,
        },
      });
      label.anchor.set(0.5);
      label.position.set(candidate.xM, candidate.yM - 10);
      overlayLabels.addChild(label);
    }
  } else {
    const site = snapshot.settlement;
    overlayGraphics
      .circle(site.xM, site.yM, 210)
      .fill({ color: 0x1e7f78, alpha: 0.94 })
      .stroke({ width: 56, color: 0xf8f4e9, alpha: 0.96 });
    overlayGraphics
      .poly([site.xM - 78, site.yM + 74, site.xM, site.yM - 96, site.xM + 78, site.yM + 74])
      .fill({ color: 0xf8f4e9, alpha: 0.95 });
  }

  if (activeTool === "survey" && hoverWorld) {
    overlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, surveyRadiusM)
      .fill({ color: 0xe2553f, alpha: 0.075 })
      .stroke({ width: 46, color: 0xe2553f, alpha: 0.86 });
    overlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, 58)
      .fill({ color: 0xe2553f, alpha: 0.95 });
  }
}

function applyCamera(): void {
  if (!worldLayer) {
    return;
  }
  worldLayer.position.set(camera.x, camera.y);
  worldLayer.scale.set(camera.scale);
}

function fitMap(): void {
  if (!snapshot) {
    return;
  }
  const mobile = window.innerWidth <= 760;
  const left = mobile ? 8 : 88;
  const right = mobile ? 8 : 332;
  const top = mobile ? 92 : 96;
  const bottom = mobile ? 126 : 56;
  const availableWidth = Math.max(220, window.innerWidth - left - right);
  const availableHeight = Math.max(220, window.innerHeight - top - bottom);
  const size = snapshot.widthMeters;
  camera.zoom = 1;
  camera.baseScale = Math.min(availableWidth / size, availableHeight / size);
  camera.scale = camera.baseScale;
  camera.x = left + (availableWidth - size * camera.scale) / 2;
  camera.y = top + (availableHeight - size * camera.scale) / 2;
  applyCamera();
}

function screenToWorld(clientX: number, clientY: number): { x: number; y: number } {
  const rect = app.canvas.getBoundingClientRect();
  return {
    x: (clientX - rect.left - camera.x) / camera.scale,
    y: (clientY - rect.top - camera.y) / camera.scale,
  };
}

function setTerrainPixels(pixels: Uint8Array): void {
  if (!snapshot) {
    return;
  }
  const size = snapshot.gridSize;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const context = canvas.getContext("2d");
  if (!context) {
    throw new Error("浏览器无法创建 2D 画布");
  }
  context.putImageData(new ImageData(new Uint8ClampedArray(pixels), size, size), 0, 0);
  const texture = Texture.from(canvas);
  if (!mapSprite) {
    mapSprite = new Sprite(texture);
    terrainLayer.addChild(mapSprite);
  } else {
    mapSprite.texture = texture;
  }
  mapSprite.position.set(0, 0);
  mapSprite.width = snapshot.widthMeters;
  mapSprite.height = snapshot.widthMeters;
}

function applyCurrentTerrain(): void {
  if (!game || !snapshot) {
    return;
  }
  if (viewMode === "surface") {
    surfacePixels ??= game.surface_rgba();
    setTerrainPixels(surfacePixels);
  } else {
    geologyPixels ??= game.geology_rgba();
    setTerrainPixels(geologyPixels);
  }
}

let simulationCarry = 0;

function syncToolButtons(): void {
  document.querySelectorAll<HTMLButtonElement>(".tool").forEach((button) => {
    button.classList.toggle("active", button.dataset.tool === activeTool);
  });
}

function setTool(tool: ToolMode): void {
  activeTool = tool;
  currentQuote = null;
  syncToolButtons();
  if (tool !== "inspect") {
    currentProbe = null;
  }
  renderInfoPanels();
  redrawOverlay();
  if (tool === "survey") {
    updateSurveyQuoteCard();
  } else if (tool === "inspect" && hoverWorld) {
    requestProbe(true);
  }
  updateCursor();
}

function setView(view: ViewMode): void {
  viewMode = view;
  document.querySelectorAll<HTMLButtonElement>("#view-controls button").forEach((button) => {
    button.classList.toggle("active", button.dataset.view === view);
  });
  applyCurrentTerrain();
  if (activeTool === "inspect" && hoverWorld) {
    requestProbe(true);
  }
}

function setSpeed(speed: number): void {
  simulationSpeed = speed;
  document.querySelectorAll<HTMLButtonElement>("#speed-controls button").forEach((button) => {
    button.classList.toggle("active", Number(button.dataset.speed) === speed);
  });
}

function updateCursor(): void {
  if (!app) {
    return;
  }
  if (panState) {
    app.canvas.style.cursor = "grabbing";
  } else if (activeTool === "pan") {
    app.canvas.style.cursor = "grab";
  } else if (activeTool === "settle" && snapshot && !snapshot.settlement) {
    app.canvas.style.cursor = "pointer";
  } else {
    app.canvas.style.cursor = "crosshair";
  }
}

function applySettlement(siteId: number): void {
  if (!game) {
    return;
  }
  try {
    game.settle(siteId);
    refreshSnapshot(true);
    activeTool = "inspect";
    syncToolButtons();
    renderInfoPanels();
    redrawOverlay();
    showToast("初始聚落已建立，现在可以探测周边地下岩层");
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

function requestQuote(at = performance.now()): void {
  if (!game || !hoverWorld || activeTool !== "survey") {
    return;
  }
  if (!at || at - lastQuoteAt > 80) {
    lastQuoteAt = at;
    try {
      currentQuote = JSON.parse(
        game.survey_quote_json(hoverWorld.x, hoverWorld.y, surveyRadiusM),
      ) as SurveyQuote;
      updateSurveyQuoteCard();
    } catch (error) {
      currentQuote = null;
      updateSurveyQuoteCard();
      showToast(errorMessage(error), "error");
    }
  }
}

function requestProbe(force = false): void {
  if (!game || !hoverWorld) {
    return;
  }
  const now = performance.now();
  if (!force && now - lastProbeAt < 90) {
    return;
  }
  lastProbeAt = now;
  try {
    currentProbe = JSON.parse(
      game.probe_cell_json(hoverWorld.x, hoverWorld.y, viewMode === "geology"),
    ) as ProbeCell;
    if (activeTool === "inspect") {
      renderCellInfo(currentProbe);
    }
  } catch (error) {
    currentProbe = null;
    if (activeTool === "inspect") {
      renderCellInfo(null);
    }
    showToast(errorMessage(error), "error");
  }
}

function performSurvey(): void {
  if (!game || !hoverWorld) {
    return;
  }
  requestQuote(performance.now() + 1000);
  if (!currentQuote) {
    return;
  }
  if (!currentQuote.affordable || currentQuote.newCells === 0) {
    showToast(currentQuote.reason ?? "当前区域无法探测", "error");
    return;
  }
  try {
    const outcome = JSON.parse(
      game.survey_circle_json(hoverWorld.x, hoverWorld.y, surveyRadiusM),
    ) as { cost: number; revealedCells: number };
    geologyPixels = null;
    currentQuote = null;
    if (viewMode === "geology") {
      applyCurrentTerrain();
    }
    refreshSnapshot(true);
    updateSurveyQuoteCard();
    requestQuote(performance.now() + 1000);
    showToast(
      `探测完成：揭示 ${outcome.revealedCells} 个网格，花费 ${formatSurveyCost(outcome.cost)}`,
    );
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

function onPointerMove(event: PointerEvent): void {
  if (panState) {
    camera.x = panState.originX + (event.clientX - panState.startX);
    camera.y = panState.originY + (event.clientY - panState.startY);
    applyCamera();
    return;
  }
  if (!snapshot) {
    return;
  }
  const world = screenToWorld(event.clientX, event.clientY);
  hoverWorld = world;
  statusCoordinates.textContent = `${(world.x / 1000).toFixed(2)} km, ${(world.y / 1000).toFixed(2)} km`;
  if (activeTool === "survey") {
    requestQuote();
  } else if (activeTool === "inspect") {
    requestProbe();
  }
  if (activeTool === "survey" || activeTool === "settle") {
    redrawOverlay();
  }
}

function onPointerDown(event: PointerEvent): void {
  if (!snapshot || !game) {
    return;
  }
  if (event.button === 1 || event.button === 2 || activeTool === "pan") {
    event.preventDefault();
    panState = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      originX: camera.x,
      originY: camera.y,
    };
    app.canvas.setPointerCapture(event.pointerId);
    updateCursor();
    return;
  }
  if (event.button !== 0) {
    return;
  }
  const world = screenToWorld(event.clientX, event.clientY);
  hoverWorld = world;
  if (activeTool === "settle" && !snapshot.settlement) {
    let nearest: SiteCandidate | null = null;
    let nearestDistance = 460;
    for (const candidate of snapshot.candidates) {
      const distance = Math.hypot(world.x - candidate.xM, world.y - candidate.yM);
      if (distance < nearestDistance) {
        nearestDistance = distance;
        nearest = candidate;
      }
    }
    if (nearest) {
      applySettlement(nearest.id);
    }
  } else if (activeTool === "survey") {
    performSurvey();
  } else if (activeTool === "inspect") {
    requestProbe(true);
  }
}

function onPointerUp(event: PointerEvent): void {
  if (panState && panState.pointerId === event.pointerId) {
    panState = null;
    if (app.canvas.hasPointerCapture(event.pointerId)) {
      app.canvas.releasePointerCapture(event.pointerId);
    }
    updateCursor();
  }
}

function onWheel(event: WheelEvent): void {
  if (!snapshot) {
    return;
  }
  event.preventDefault();
  const before = screenToWorld(event.clientX, event.clientY);
  const nextZoom = Math.min(9, Math.max(0.55, camera.zoom * Math.exp(-event.deltaY * 0.0012)));
  camera.zoom = nextZoom;
  camera.scale = camera.baseScale * camera.zoom;
  const rect = app.canvas.getBoundingClientRect();
  const screenX = event.clientX - rect.left;
  const screenY = event.clientY - rect.top;
  camera.x = screenX - before.x * camera.scale;
  camera.y = screenY - before.y * camera.scale;
  applyCamera();
}

function populateRulesUi(): void {
  goalSelect.replaceChildren();
  for (const [key, goal] of Object.entries(rules.goals)) {
    const option = document.createElement("option");
    option.value = key;
    option.textContent = goal.label;
    goalSelect.append(option);
  }
  goalSelect.value = "sandbox";

  document.querySelectorAll<HTMLInputElement>('input[name="map"]').forEach((input) => {
    const preset = rules.mapPresets[input.value as MapKey];
    if (!preset) {
      return;
    }
    const strong = input.closest("label")?.querySelector("strong");
    const small = input.closest("label")?.querySelector("small");
    if (strong) {
      strong.textContent = preset.label;
    }
    if (small) {
      small.textContent = `${(preset.widthMeters / 1000).toFixed(1)} × ${(preset.widthMeters / 1000).toFixed(1)} km · ${preset.gridSize} × ${preset.gridSize} 网格`;
    }
  });
}

function openNewGameModal(): void {
  modal.hidden = false;
  modal.classList.remove("closing");
  seedInput.focus();
  seedInput.select();
}

function closeNewGameModal(): void {
  if (!game) {
    return;
  }
  modal.classList.add("closing");
  window.setTimeout(() => {
    modal.hidden = true;
    modal.classList.remove("closing");
  }, 160);
}

function nextPaint(): Promise<void> {
  return new Promise((resolve) => {
    requestAnimationFrame(() => window.setTimeout(resolve, 10));
  });
}

async function startNewGame(): Promise<void> {
  const formData = new FormData(newGameForm);
  const seed = Math.max(0, Math.min(0xffff_ffff, Number(seedInput.value) || 0)) >>> 0;
  const mapKey = String(formData.get("map") ?? "local") as MapKey;
  const budgetMode = String(formData.get("budget") ?? "budget") as BudgetMode;
  const goalKey = String(formData.get("goal") ?? "sandbox");

  startButton.disabled = true;
  startButton.textContent = "正在生成地形与水文…";
  await nextPaint();

  try {
    const nextGame = new SwiftMetroGame(seed, mapKey, budgetMode, goalKey);
    if (game) {
      game.free();
    }
    game = nextGame;
    snapshot = JSON.parse(game.snapshot_json()) as GameSnapshot;
    surfacePixels = null;
    geologyPixels = null;
    currentQuote = null;
    currentProbe = null;
    hoverWorld = null;
    simulationCarry = 0;
    lastRevision = -1;
    viewMode = "surface";
    document.querySelectorAll<HTMLButtonElement>("#view-controls button").forEach((button) => {
      button.classList.toggle("active", button.dataset.view === "surface");
    });
    setSpeed(0);
    fitMap();
    applyCurrentTerrain();
    refreshSnapshot(true);
    setTool(snapshot.settlement ? "inspect" : "settle");
    closeNewGameModal();
    showToast(`${snapshot.mapLabel}已生成：种子 ${snapshot.seed}`);
  } catch (error) {
    showToast(errorMessage(error), "error");
  } finally {
    startButton.disabled = false;
    startButton.textContent = "生成地图并开始";
  }
}

function bindUi(): void {
  document.querySelectorAll<HTMLButtonElement>(".tool").forEach((button) => {
    button.addEventListener("click", () => setTool(button.dataset.tool as ToolMode));
  });
  document.querySelectorAll<HTMLButtonElement>("#speed-controls button").forEach((button) => {
    button.addEventListener("click", () => setSpeed(Number(button.dataset.speed ?? 0)));
  });
  document.querySelectorAll<HTMLButtonElement>("#view-controls button").forEach((button) => {
    button.addEventListener("click", () => setView(button.dataset.view as ViewMode));
  });
  byId<HTMLButtonElement>("new-game-button").addEventListener("click", openNewGameModal);
  byId<HTMLButtonElement>("close-modal").addEventListener("click", closeNewGameModal);
  newGameForm.addEventListener("submit", (event) => {
    event.preventDefault();
    void startNewGame();
  });
  surveyRadiusInput.addEventListener("input", () => {
    surveyRadiusM = Number(surveyRadiusInput.value);
    currentQuote = null;
    updateHud();
    updateSurveyQuoteCard();
    redrawOverlay();
    if (activeTool === "survey" && hoverWorld) {
      requestQuote(performance.now() + 1000);
    }
  });
  window.addEventListener("resize", fitMap);
  window.addEventListener("pointerup", onPointerUp);
}

async function initPixi(): Promise<void> {
  app = new Application();
  await app.init({
    background: "#c8c5b6",
    antialias: true,
    autoDensity: true,
    resolution: Math.min(window.devicePixelRatio || 1, 2),
    resizeTo: window,
  });
  canvasHost.append(app.canvas);
  worldLayer = new Container();
  terrainLayer = new Container();
  overlayLayer = new Container();
  overlayGraphics = new Graphics();
  overlayLabels = new Container();
  overlayLayer.addChild(overlayGraphics, overlayLabels);
  worldLayer.addChild(terrainLayer, overlayLayer);
  app.stage.addChild(worldLayer);

  app.canvas.addEventListener("pointermove", onPointerMove);
  app.canvas.addEventListener("pointerdown", onPointerDown);
  app.canvas.addEventListener("pointerup", onPointerUp);
  app.canvas.addEventListener("pointercancel", onPointerUp);
  app.canvas.addEventListener("pointerleave", () => {
    hoverWorld = null;
    statusCoordinates.textContent = "";
    if (activeTool === "survey") {
      currentQuote = null;
      updateSurveyQuoteCard();
      redrawOverlay();
    }
  });
  app.canvas.addEventListener("wheel", onWheel, { passive: false });
  app.canvas.addEventListener("contextmenu", (event) => event.preventDefault());
}

function animate(now: number): void {
  const delta = Math.min(120, now - lastFrameAt);
  lastFrameAt = now;
  if (game && snapshot) {
    if (simulationSpeed > 0) {
      simulationCarry += delta * simulationSpeed;
      const wholeMilliseconds = Math.floor(simulationCarry);
      if (wholeMilliseconds > 0) {
        simulationCarry -= wholeMilliseconds;
        game.advance_ms(wholeMilliseconds);
      }
    }
    if (now - lastSnapshotAt > 125) {
      lastSnapshotAt = now;
      refreshSnapshot();
    }
  }
  requestAnimationFrame(animate);
}

async function bootstrap(): Promise<void> {
  await init();
  const version = swiftmetro_version();
  rules = JSON.parse(game_rules_json()) as RulesConfig;
  populateRulesUi();
  await initPixi();
  bindUi();
  setSpeed(0);
  updateCursor();
  statusMessage.textContent = `Rust 模拟内核 v${version} 已加载，请创建新城市`;
  openNewGameModal();
  requestAnimationFrame(animate);
}

void bootstrap().catch((error) => {
  statusMessage.textContent = `引擎初始化失败：${errorMessage(error)}`;
  modal.hidden = true;
  showToast(errorMessage(error), "error");
});


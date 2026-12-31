import "./styles.css";
import init, {
  game_rules_json,
  SwiftMetroGame,
  swiftmetro_version,
} from "./wasm/swiftmetro_wasm.js";
import { Application, Container, Graphics, Sprite, Text, Texture } from "pixi.js";

type MapKey = "local" | "metro";
type BudgetMode = "budget" | "unlimited";
type ToolMode = "settle" | "station" | "track" | "survey" | "inspect" | "pan";
type StationForm = "ground" | "elevated" | "underground";
type StructureMode = "auto" | "ground" | "elevated" | "tunnel";
type ViewMode = "surface" | "geology";

interface StationTemplateSpec {
  label: string;
  tracks: number;
  groups: Array<{ id: number; kind: string; level: number; tracks: number[] }>;
  costMultiplier: number;
  terminal?: boolean;
}

interface RulesConfig {
  mapPresets: Record<MapKey, { label: string; widthMeters: number; gridSize: number; cellMeters: number }>;
  stationTemplates: Record<string, StationTemplateSpec>;
  goals: Record<string, { label: string; objectives: unknown[] }>;
}

interface Building {
  id: number;
  cellX: number;
  cellY: number;
  xM: number;
  yM: number;
  kind: "residential" | "workplace" | "mall" | "hospital";
  level: number;
  residents: number;
  jobs: number;
  value: number;
  establishedDay: number;
}

interface Station {
  id: number;
  nodeId: number;
  name: string;
  form: StationForm;
  templateId: string;
  platformLengthCars: number;
  lineCapacity: number;
  xM: number;
  yM: number;
  platformGroups: Array<{ id: number; kind: string; level: number; tracks: number[] }>;
  totalTracks: number;
  terminal: boolean;
  assignedLines: Array<{ lineId: number; track: number }>;
}

interface TrackNode {
  id: number;
  xM: number;
  yM: number;
  headingRad: number | null;
  stationId: number | null;
}

interface TrackPoint {
  x: number;
  y: number;
}

interface TrackEdge {
  id: number;
  fromNodeId: number;
  toNodeId: number;
  requestedMode: StructureMode;
  resolvedMode: Exclude<StructureMode, "auto">;
  control1: TrackPoint;
  control2: TrackPoint;
  lengthM: number;
  cost: number;
  pierCount: number;
  piers: TrackPoint[];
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
    trackEdges: number;
    trackNodes: number;
  };
  buildings: Building[];
  stations: Station[];
  trackNodes: TrackNode[];
  trackEdges: TrackEdge[];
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

interface StationQuote {
  name: string;
  xM: number;
  yM: number;
  form: StationForm;
  templateId: string;
  platformLengthCars: number;
  lineCapacity: number;
  valid: boolean;
  reason: string | null;
  engineeringCost: number;
  demolitionCost: number;
  demolitionCount: number;
  displacedResidents: number;
  displacedJobs: number;
  totalCost: number;
  affordable: boolean;
  footprintRadiusM: number;
}

interface TrackQuote {
  fromNodeId: number;
  targetNodeId: number | null;
  targetXM: number;
  targetYM: number;
  requestedMode: StructureMode;
  resolvedMode: Exclude<StructureMode, "auto"> | null;
  valid: boolean;
  reason: string | null;
  from: TrackPoint;
  to: TrackPoint;
  control1: TrackPoint;
  control2: TrackPoint;
  lengthM: number;
  engineeringCost: number;
  demolitionCost: number;
  demolitionCount: number;
  totalCost: number;
  affordable: boolean;
  pierCount: number;
  allowedModes: Array<Exclude<StructureMode, "auto">>;
  tunnelLayer: number | null;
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
const stationPanel = byId<HTMLElement>("station-panel");
const trackPanel = byId<HTMLElement>("track-panel");
const stationFormSelect = byId<HTMLSelectElement>("station-form");
const stationTemplateSelect = byId<HTMLSelectElement>("station-template");
const stationLineCapacityInput = byId<HTMLInputElement>("station-line-capacity");
const stationPlatformLengthSelect = byId<HTMLSelectElement>("station-platform-length");
const stationQuoteCard = byId<HTMLDivElement>("station-quote");
const trackQuoteCard = byId<HTMLDivElement>("track-quote");
const nodeHeadingBox = byId<HTMLDivElement>("node-heading-box");
const nodeHeadingInput = byId<HTMLInputElement>("node-heading");
const nodeHeadingLabel = byId<HTMLElement>("node-heading-label");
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
let trackMode: StructureMode = "auto";
let trackStartNodeId: number | null = null;
let currentQuote: SurveyQuote | null = null;
let currentStationQuote: StationQuote | null = null;
let currentTrackQuote: TrackQuote | null = null;
let currentProbe: ProbeCell | null = null;
let hoverWorld: { x: number; y: number } | null = null;
let lastQuoteAt = 0;
let lastStationQuoteAt = 0;
let lastTrackQuoteAt = 0;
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
  const showStation = activeTool === "station";
  const showTrack = activeTool === "track";
  const showSurvey = activeTool === "survey";
  const showInspect = activeTool === "inspect";
  stationPanel.hidden = !showStation;
  trackPanel.hidden = !showTrack;
  surveyPanel.hidden = !showSurvey;
  inspectPanel.hidden = !showInspect;
  settlementPanel.hidden = showStation || showTrack || showSurvey || showInspect;

  if (showStation) {
    updateStationQuoteCard();
  } else if (showTrack) {
    updateNodeHeadingControl();
    updateTrackQuoteCard();
  } else if (showSurvey) {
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
    button.dataset.worldX = String(candidate.xM);
    button.dataset.worldY = String(candidate.yM);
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
  const stats = snapshot?.stats;
  const metrics = stats
    ? `
      <div class="station-metrics">
        <div><strong>${stats.population}</strong><span>人口</span></div>
        <div><strong>${stats.jobs}</strong><span>岗位</span></div>
        <div><strong>${stats.buildings}</strong><span>建筑</span></div>
      </div>
      <div class="station-metrics">
        <div><strong>${stats.stations}</strong><span>车站</span></div>
        <div><strong>${stats.trackEdges}</strong><span>轨道段</span></div>
        <div><strong>${Math.round(stats.hospitalCoverage * 100)}%</strong><span>医疗覆盖</span></div>
      </div>`
    : "";
  candidateList.innerHTML = `
    <div class="quote-card">
      <span>聚落坐标</span>
      <strong>${(settlement.xM / 1000).toFixed(1)} km · ${(settlement.yM / 1000).toFixed(1)} km</strong>
    </div>
    ${metrics}
    <div class="cell-info">${goalsHtml}</div>
    <p class="hint">选择“车站”放置站点，再选择“轨道”从站点或自由节点开始铺设。探测完成后再尝试地下或高架工程。</p>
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

function cubicPoint(p0: TrackPoint, c1: TrackPoint, c2: TrackPoint, p3: TrackPoint, t: number): TrackPoint {
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return {
    x: p0.x * a + c1.x * b + c2.x * c + p3.x * d,
    y: p0.y * a + c1.y * b + c2.y * c + p3.y * d,
  };
}

function curvePoints(
  p0: TrackPoint,
  c1: TrackPoint,
  c2: TrackPoint,
  p3: TrackPoint,
  count = 24,
): TrackPoint[] {
  return Array.from({ length: count + 1 }, (_, index) =>
    cubicPoint(p0, c1, c2, p3, index / count),
  );
}

function edgeCurve(edge: TrackEdge): TrackPoint[] | null {
  if (!snapshot) {
    return null;
  }
  const from = snapshot.trackNodes.find((node) => node.id === edge.fromNodeId);
  const to = snapshot.trackNodes.find((node) => node.id === edge.toNodeId);
  if (!from || !to) {
    return null;
  }
  return curvePoints(
    { x: from.xM, y: from.yM },
    edge.control1,
    edge.control2,
    { x: to.xM, y: to.yM },
  );
}

function strokePolyline(
  graphics: Graphics,
  points: TrackPoint[],
  color: number,
  width: number,
  alpha = 1,
  dashed = false,
): void {
  if (points.length < 2) {
    return;
  }
  let hasPath = false;
  for (let index = 0; index < points.length - 1; index += 1) {
    if (dashed && index % 2 === 1) {
      hasPath = false;
      continue;
    }
    const a = points[index];
    const b = points[index + 1];
    if (!hasPath) {
      graphics.moveTo(a.x, a.y);
      hasPath = true;
    }
    graphics.lineTo(b.x, b.y);
    if (dashed) {
      hasPath = false;
    }
  }
  graphics.stroke({ color, width, alpha, cap: "round", join: "round" });
}

function redrawOverlay(): void {
  if (!overlayGraphics || !snapshot) {
    return;
  }
  overlayGraphics.clear();
  overlayLabels.removeChildren().forEach((child) => child.destroy());

  if (snapshot.settlement) {
    const buildingColours: Record<Building["kind"], number> = {
      residential: 0xefd089,
      workplace: 0x7898b2,
      mall: 0xe78063,
      hospital: 0x76b9a9,
    };
    for (const building of snapshot.buildings) {
      const half = 58 + building.level * 22;
      overlayGraphics
        .rect(building.xM - half, building.yM - half, half * 2, half * 2)
        .fill({ color: buildingColours[building.kind], alpha: 0.95 })
        .stroke({ color: 0xffffff, width: 18, alpha: 0.72 });
      if (building.kind === "hospital") {
        overlayGraphics
          .rect(building.xM - 22, building.yM - 68, 44, 136)
          .fill({ color: 0xffffff, alpha: 0.92 });
        overlayGraphics
          .rect(building.xM - 68, building.yM - 22, 136, 44)
          .fill({ color: 0xffffff, alpha: 0.92 });
      }
    }
  }

  for (const edge of snapshot.trackEdges) {
    const points = edgeCurve(edge);
    if (!points) {
      continue;
    }
    if (edge.resolvedMode === "tunnel") {
      strokePolyline(overlayGraphics, points, 0x625987, 62, 0.96, true);
      strokePolyline(overlayGraphics, points, 0xe9e4f4, 16, 0.48, true);
    } else if (edge.resolvedMode === "elevated") {
      strokePolyline(overlayGraphics, points, 0x8f5b28, 74, 0.95);
      strokePolyline(overlayGraphics, points, 0xdda14b, 48, 1);
    } else {
      strokePolyline(overlayGraphics, points, 0x101a20, 70, 0.92);
      strokePolyline(overlayGraphics, points, 0x344852, 42, 1);
    }
    for (const pier of edge.piers) {
      overlayGraphics
        .circle(pier.x, pier.y, 72)
        .fill({ color: 0xf6efe0, alpha: 0.98 })
        .stroke({ color: 0xa3682f, width: 24, alpha: 0.95 });
    }
  }

  const degree = new Map<number, number>();
  for (const edge of snapshot.trackEdges) {
    degree.set(edge.fromNodeId, (degree.get(edge.fromNodeId) ?? 0) + 1);
    degree.set(edge.toNodeId, (degree.get(edge.toNodeId) ?? 0) + 1);
  }
  for (const node of snapshot.trackNodes) {
    const station = node.stationId === null
      ? undefined
      : snapshot.stations.find((candidate) => candidate.id === node.stationId);
    if (station) {
      const formColour =
        station.form === "ground" ? 0x1e7f78 : station.form === "elevated" ? 0xd08936 : 0x625987;
      overlayGraphics
        .circle(node.xM, node.yM, 185)
        .fill({ color: 0xf8f4e9, alpha: 0.98 })
        .stroke({ color: formColour, width: 58, alpha: 0.98 });
      overlayGraphics
        .circle(node.xM, node.yM, 68)
        .fill({ color: formColour, alpha: 1 });
      const label = new Text({
        text: station.name,
        style: {
          fontFamily: "Segoe UI, sans-serif",
          fontSize: 118,
          fontWeight: "700",
          fill: 0x17252c,
          stroke: { color: 0xf8f4e9, width: 26 },
        },
      });
      label.anchor.set(0.5, 1);
      label.position.set(node.xM, node.yM - 195);
      overlayLabels.addChild(label);
    } else {
      const junction = (degree.get(node.id) ?? 0) >= 3;
      overlayGraphics
        .circle(node.xM, node.yM, junction ? 105 : 72)
        .fill({ color: junction ? 0xe2553f : 0x17252c, alpha: 0.98 })
        .stroke({ color: 0xf8f4e9, width: 24, alpha: 0.95 });
    }
    if (node.id === trackStartNodeId) {
      overlayGraphics
        .circle(node.xM, node.yM, 290)
        .stroke({ color: 0xe2553f, width: 42, alpha: 0.94 });
    }
  }

  if (activeTool === "track" && currentTrackQuote && trackStartNodeId !== null) {
    const previewPoints = curvePoints(
      currentTrackQuote.from,
      currentTrackQuote.control1,
      currentTrackQuote.control2,
      currentTrackQuote.to,
    );
    const good = currentTrackQuote.valid && currentTrackQuote.affordable;
    const previewColour = good ? 0x1e9a8c : 0xe2553f;
    strokePolyline(overlayGraphics, previewPoints, 0xffffff, 112, 0.78);
    strokePolyline(overlayGraphics, previewPoints, previewColour, 68, 0.94);
    overlayGraphics
      .circle(currentTrackQuote.to.x, currentTrackQuote.to.y, 115)
      .fill({ color: previewColour, alpha: 0.94 })
      .stroke({ color: 0xffffff, width: 28, alpha: 0.9 });
  }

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
      .circle(site.xM, site.yM, 150)
      .stroke({ color: 0x1e7f78, width: 34, alpha: 0.55 });
  }

  if (activeTool === "station" && hoverWorld && currentStationQuote) {
    const good = currentStationQuote.valid && currentStationQuote.affordable;
    overlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, currentStationQuote.footprintRadiusM)
      .fill({ color: good ? 0x1e9a8c : 0xe2553f, alpha: 0.12 })
      .stroke({ color: good ? 0x1e9a8c : 0xe2553f, width: 48, alpha: 0.9 });
    overlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, 82)
      .fill({ color: good ? 0x1e9a8c : 0xe2553f, alpha: 0.94 });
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
  currentStationQuote = null;
  currentTrackQuote = null;
  if (tool !== "track") {
    trackStartNodeId = null;
  }
  syncToolButtons();
  if (tool !== "inspect") {
    currentProbe = null;
  }
  renderInfoPanels();
  redrawOverlay();
  if (tool === "survey") {
    updateSurveyQuoteCard();
  } else if (tool === "station" && hoverWorld) {
    requestStationQuote(true);
  } else if (tool === "track" && hoverWorld && trackStartNodeId !== null) {
    requestTrackQuote(true);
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
    activeTool = "station";
    syncToolButtons();
    renderInfoPanels();
    redrawOverlay();
    updateCursor();
    showToast("初始聚落已建立：先探测地质，再建车站并铺设自由轨道");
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
  if (activeTool === "station") {
    requestStationQuote();
  } else if (activeTool === "track" && trackStartNodeId !== null) {
    requestTrackQuote();
  } else if (activeTool === "survey") {
    requestQuote();
  } else if (activeTool === "inspect") {
    requestProbe();
  }
  if (
    activeTool === "station" ||
    activeTool === "track" ||
    activeTool === "survey" ||
    activeTool === "settle"
  ) {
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
  } else if (activeTool === "station") {
    buildStationAtCursor();
  } else if (activeTool === "track") {
    performTrackClick();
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

  stationTemplateSelect.replaceChildren();
  for (const [key, template] of Object.entries(rules.stationTemplates)) {
    const option = document.createElement("option");
    option.value = key;
    option.textContent = `${template.label} · ${template.tracks} 股道`;
    stationTemplateSelect.append(option);
  }
  stationTemplateSelect.value = rules.stationTemplates["island2"] ? "island2" : Object.keys(rules.stationTemplates)[0] ?? "";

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
    currentStationQuote = null;
    currentTrackQuote = null;
    trackStartNodeId = null;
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
  for (const element of [
    stationFormSelect,
    stationTemplateSelect,
    stationLineCapacityInput,
    stationPlatformLengthSelect,
  ]) {
    element.addEventListener("input", () => {
      currentStationQuote = null;
      updateStationQuoteCard();
      if (activeTool === "station" && hoverWorld) {
        requestStationQuote(true);
      }
      redrawOverlay();
    });
  }

  document.querySelectorAll<HTMLButtonElement>("#track-modes button").forEach((button) => {
    button.addEventListener("click", () => {
      trackMode = button.dataset.mode as StructureMode;
      document.querySelectorAll<HTMLButtonElement>("#track-modes button").forEach((candidate) => {
        candidate.classList.toggle("active", candidate === button);
      });
      currentTrackQuote = null;
      updateTrackQuoteCard();
      if (activeTool === "track" && hoverWorld && trackStartNodeId !== null) {
        requestTrackQuote(true);
      }
      redrawOverlay();
    });
  });

  nodeHeadingInput.addEventListener("input", () => {
    if (!game || trackStartNodeId === null) {
      return;
    }
    try {
      const degrees = Number(nodeHeadingInput.value);
      game.set_node_heading(trackStartNodeId, degrees);
      nodeHeadingLabel.textContent = `${degrees}°`;
      refreshSnapshot(true);
      requestTrackQuote(true);
    } catch (error) {
      showToast(errorMessage(error), "error");
      updateNodeHeadingControl();
    }
  });

  window.addEventListener("resize", fitMap);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") {
      return;
    }
    if (!modal.hidden) {
      closeNewGameModal();
    } else if (activeTool === "track" && trackStartNodeId !== null) {
      cancelTrackDrawing();
      showToast("已取消当前轨道起点");
    }
  });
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
    } else if (activeTool === "station") {
      currentStationQuote = null;
      updateStationQuoteCard();
    } else if (activeTool === "track") {
      currentTrackQuote = null;
      updateTrackQuoteCard();
    }
    redrawOverlay();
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






function currentStationInput(): {
  name: string;
  form: StationForm;
  templateId: string;
  platformLengthCars: number;
  lineCapacity: number;
} {
  return {
    name: "",
    form: stationFormSelect.value as StationForm,
    templateId: stationTemplateSelect.value,
    platformLengthCars: Number(stationPlatformLengthSelect.value),
    lineCapacity: Math.max(1, Math.min(12, Math.round(Number(stationLineCapacityInput.value) || 1))),
  };
}

function updateStationQuoteCard(): void {
  if (!currentStationQuote) {
    stationQuoteCard.classList.remove("bad");
    stationQuoteCard.innerHTML = `<span>将鼠标移到地图上预览车站方案</span>`;
    return;
  }
  const quote = currentStationQuote;
  const bad = !quote.valid || !quote.affordable;
  stationQuoteCard.classList.toggle("bad", bad);
  const status = quote.reason ?? "点击地图立即建成";
  stationQuoteCard.innerHTML = `
    <span>${escapeHtml(quote.templateId)} · ${quote.lineCapacity} 条接入线 · ${quote.platformLengthCars} 节站台</span>
    <strong>${formatMoney(quote.totalCost, false)}</strong>
    <div class="quote-grid">
      <span>土建费用</span><strong>${formatMoney(quote.engineeringCost, false)}</strong>
      <span>征地 ${quote.demolitionCount} 栋</span><strong>${formatMoney(quote.demolitionCost, false)}</strong>
      <span>站体占地</span><strong>${Math.round(quote.footprintRadiusM)} m 半径</strong>
      <span>搬迁居民/岗位</span><strong>${quote.displacedResidents} / ${quote.displacedJobs}</strong>
    </div>
    <span>${escapeHtml(status)}</span>
  `;
}

function updateTrackQuoteCard(): void {
  if (!currentTrackQuote) {
    trackQuoteCard.classList.remove("bad");
    trackQuoteCard.innerHTML = `<span>选择起点后预览长度、结构、桥墩与征地费用</span>`;
    return;
  }
  const quote = currentTrackQuote;
  const bad = !quote.valid || !quote.affordable;
  trackQuoteCard.classList.toggle("bad", bad);
  const mode = quote.resolvedMode ? modeLabel(quote.resolvedMode) : "无可行结构";
  const status = quote.reason ?? "点击目标位置或节点完成铺设";
  trackQuoteCard.innerHTML = `
    <span>${mode} · ${(quote.lengthM / 1000).toFixed(2)} km · ${quote.pierCount} 个桥墩</span>
    <strong>${formatMoney(quote.totalCost, false)}</strong>
    <div class="quote-grid">
      <span>工程费用</span><strong>${formatMoney(quote.engineeringCost, false)}</strong>
      <span>征地 ${quote.demolitionCount} 栋</span><strong>${formatMoney(quote.demolitionCost, false)}</strong>
      <span>可选结构</span><strong>${quote.allowedModes.map(modeLabel).join(" / ") || "—"}</strong>
      <span>隧道岩层</span><strong>${quote.tunnelLayer === null ? "—" : `第 ${quote.tunnelLayer + 1} 层`}</strong>
    </div>
    <span>${escapeHtml(status)}</span>
  `;
}

function updateNodeHeadingControl(): void {
  if (trackStartNodeId === null || !snapshot) {
    nodeHeadingBox.hidden = true;
    return;
  }
  const node = snapshot.trackNodes.find((candidate) => candidate.id === trackStartNodeId);
  if (!node) {
    trackStartNodeId = null;
    nodeHeadingBox.hidden = true;
    return;
  }
  nodeHeadingBox.hidden = false;
  if (node.headingRad === null) {
    nodeHeadingLabel.textContent = "自动";
  } else {
    const degrees = Math.round((node.headingRad * 180) / Math.PI);
    nodeHeadingInput.value = String(degrees);
    nodeHeadingLabel.textContent = `${degrees}°`;
  }
}

function modeLabel(mode: Exclude<StructureMode, "auto">): string {
  const labels: Record<Exclude<StructureMode, "auto">, string> = {
    ground: "地面",
    elevated: "高架/桥梁",
    tunnel: "隧道",
  };
  return labels[mode];
}



function requestStationQuote(force = false): void {
  if (!game || !hoverWorld || activeTool !== "station") {
    return;
  }
  const now = performance.now();
  if (!force && now - lastStationQuoteAt < 90) {
    return;
  }
  lastStationQuoteAt = now;
  try {
    currentStationQuote = JSON.parse(
      game.station_quote_json(hoverWorld.x, hoverWorld.y, JSON.stringify(currentStationInput())),
    ) as StationQuote;
    updateStationQuoteCard();
    redrawOverlay();
  } catch (error) {
    currentStationQuote = null;
    updateStationQuoteCard();
    showToast(errorMessage(error), "error");
  }
}

function buildStationAtCursor(): void {
  if (!game || !snapshot || !hoverWorld) {
    return;
  }
  if (!snapshot.settlement) {
    showToast("请先选择初始聚落，再建设车站", "error");
    return;
  }
  try {
    const input = currentStationInput();
    const outcome = JSON.parse(
      game.build_station_json(hoverWorld.x, hoverWorld.y, JSON.stringify(input)),
    ) as { stationId: number; totalCost: number; demolitionCount: number };
    currentStationQuote = null;
    refreshSnapshot(true);
    renderInfoPanels();
    redrawOverlay();
    showToast(
      `车站 #${outcome.stationId} 建成，花费 ${formatMoney(outcome.totalCost, false)}，征地 ${outcome.demolitionCount} 栋`,
    );
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

function nearestTrackNode(point: TrackPoint, maxDistanceM: number): TrackNode | null {
  if (!snapshot) {
    return null;
  }
  let nearest: TrackNode | null = null;
  let nearestDistance = maxDistanceM;
  for (const node of snapshot.trackNodes) {
    const distance = Math.hypot(point.x - node.xM, point.y - node.yM);
    if (distance < nearestDistance) {
      nearestDistance = distance;
      nearest = node;
    }
  }
  return nearest;
}

function requestTrackQuote(force = false): void {
  if (
    !game ||
    !hoverWorld ||
    activeTool !== "track" ||
    trackStartNodeId === null
  ) {
    return;
  }
  const now = performance.now();
  if (!force && now - lastTrackQuoteAt < 75) {
    return;
  }
  lastTrackQuoteAt = now;
  const targetNode = nearestTrackNode(hoverWorld, 360);
  const canSnap = targetNode !== null && targetNode.id !== trackStartNodeId;
  const targetNodeId = canSnap ? targetNode.id : 0;
  const targetX = canSnap ? targetNode.xM : hoverWorld.x;
  const targetY = canSnap ? targetNode.yM : hoverWorld.y;
  try {
    currentTrackQuote = JSON.parse(
      game.track_quote_json(
        trackStartNodeId,
        targetX,
        targetY,
        targetNodeId,
        trackMode,
      ),
    ) as TrackQuote;
    updateTrackQuoteCard();
    redrawOverlay();
  } catch (error) {
    currentTrackQuote = null;
    updateTrackQuoteCard();
    showToast(errorMessage(error), "error");
  }
}

function cancelTrackDrawing(): void {
  trackStartNodeId = null;
  currentTrackQuote = null;
  updateNodeHeadingControl();
  updateTrackQuoteCard();
  redrawOverlay();
}

function performTrackClick(): void {
  if (!game || !snapshot || !hoverWorld) {
    return;
  }
  if (!snapshot.settlement) {
    showToast("请先选择初始聚落，再铺设轨道", "error");
    return;
  }
  if (trackStartNodeId === null) {
    const existing = nearestTrackNode(hoverWorld, 320);
    try {
      if (existing) {
        trackStartNodeId = existing.id;
      } else {
        const nodeId = game.add_track_node(hoverWorld.x, hoverWorld.y);
        refreshSnapshot(true);
        trackStartNodeId = nodeId;
      }
      currentTrackQuote = null;
      updateNodeHeadingControl();
      updateTrackQuoteCard();
      redrawOverlay();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
    return;
  }

  const nearNode = nearestTrackNode(hoverWorld, 360);
  if (nearNode?.id === trackStartNodeId) {
    cancelTrackDrawing();
    showToast("已取消当前轨道起点");
    return;
  }
  requestTrackQuote(true);
  if (!currentTrackQuote || !currentTrackQuote.valid) {
    showToast(currentTrackQuote?.reason ?? "当前曲线无法施工", "error");
    return;
  }
  if (!currentTrackQuote.affordable) {
    showToast(currentTrackQuote.reason ?? "资金不足", "error");
    return;
  }
  try {
    const targetNodeId = nearNode?.id ?? 0;
    const targetX = nearNode?.xM ?? hoverWorld.x;
    const targetY = nearNode?.yM ?? hoverWorld.y;
    const outcome = JSON.parse(
      game.build_track_json(
        trackStartNodeId,
        targetX,
        targetY,
        targetNodeId,
        trackMode,
      ),
    ) as {
      edgeId: number;
      toNodeId: number;
      resolvedMode: Exclude<StructureMode, "auto">;
      lengthM: number;
      totalCost: number;
      demolitionCount: number;
    };
    refreshSnapshot(true);
    trackStartNodeId = outcome.toNodeId;
    currentTrackQuote = null;
    updateNodeHeadingControl();
    updateTrackQuoteCard();
    redrawOverlay();
    showToast(
      `轨道段 #${outcome.edgeId} 建成：${modeLabel(outcome.resolvedMode)}，${(outcome.lengthM / 1000).toFixed(2)} km，花费 ${formatMoney(outcome.totalCost, false)}`,
    );
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

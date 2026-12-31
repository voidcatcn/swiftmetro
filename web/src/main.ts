import "./styles.css";
import init, {
  game_rules_json,
  SwiftMetroGame,
  swiftmetro_version,
} from "./wasm/swiftmetro_wasm.js";
import { Application, Container, Graphics, Sprite, Text, Texture } from "pixi.js";

type MapKey = "local" | "metro";
type BudgetMode = "budget" | "unlimited";
type ToolMode = "settle" | "station" | "track" | "line" | "survey" | "inspect" | "demolish" | "pan";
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
  direction: "bidirectional" | "forward" | "backward";
  priority: number;
}

interface TrainComposition {
  cars: number;
  trainType: "a" | "b";
}

interface LineWaypoint {
  nodeId: number;
  stationId: number | null;
}

interface TransitLine {
  id: number;
  name: string;
  color: string;
  waypoints: LineWaypoint[];
  closedLoop: boolean;
  routeNodes: number[];
  routeEdges: number[];
  stopStationIds: number[];
  stopRouteIndices: number[];
  routeLengthM: number;
  trainComposition: TrainComposition | null;
  trainCount: number;
  headwayS: number;
  valid: boolean;
  error: string | null;
}

interface Train {
  id: number;
  lineId: number;
  composition: TrainComposition;
  compositionLabel: string;
  capacity: number;
  maxSpeedMps: number;
  atNodeIndex: number;
  fromIndex: number;
  toIndex: number;
  progressM: number;
  direction: number;
  currentEdgeId: number | null;
  speedMps: number;
  dwellRemainingS: number;
  pendingStopProcessing: boolean;
  blocked: boolean;
  passengerIds: number[];
  xM: number;
  yM: number;
  headingRad: number;
}

interface Passenger {
  id: number;
  originBuildingId: number;
  destinationBuildingId: number;
  originXM: number;
  originYM: number;
  destinationXM: number;
  destinationYM: number;
  xM: number;
  yM: number;
  plan: Array<{
    lineId: number;
    boardStationId: number;
    alightStationId: number;
    rideTimeS: number;
  }>;
  legIndex: number;
  finalStationId: number;
  destinationWalkS: number;
  state: { type: string; station_id?: number; train_id?: number };
  waitingS: number;
}

interface SiteCandidate {
  id: number;
  xM: number;
  yM: number;
  score: number;
  estimatedPopulation: number;
  label: string;
}

interface TrackAngleOption {
  headingDegrees: number;
  handleRadians: number;
  offsetDegrees: number;
  label: string;
}

interface DemolitionTarget {
  kind: "station" | "node" | "edge";
  id: number;
  nodeId?: number;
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
  lines: TransitLine[];
  trains: Train[];
  passengers: Passenger[];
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
  mode: "build" | "upgrade";
  stationId: number | null;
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

interface SaveRecord {
  id: string;
  name: string;
  savedAt: number;
  seed: number;
  mapKey: MapKey;
  mapLabel: string;
  gameDay: number;
  population: number;
  money: number;
  fundsUnlimited: boolean;
  bytes: ArrayBuffer;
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
const mainMenu = byId<HTMLElement>("main-menu");
const continueGameButton = byId<HTMLButtonElement>("continue-game-button");
const continueSaveLabel = byId<HTMLElement>("continue-save-label");
const menuNewGameButton = byId<HTMLButtonElement>("menu-new-game-button");
const menuLoadGameButton = byId<HTMLButtonElement>("menu-load-game-button");
const modal = byId<HTMLDivElement>("new-game-modal");
const newGameForm = byId<HTMLFormElement>("new-game-form");
const seedInput = byId<HTMLInputElement>("seed-input");
const goalSelect = byId<HTMLSelectElement>("goal-select");
const startButton = newGameForm.querySelector<HTMLButtonElement>(".start-button")!;
const candidateList = byId<HTMLDivElement>("candidate-list");
const settlementPanel = byId<HTMLElement>("settlement-panel");
const stationPanel = byId<HTMLElement>("station-panel");
const stationSelection = byId<HTMLDivElement>("station-selection");
const stationSelectionName = byId<HTMLElement>("station-selection-name");
const cancelStationSelectionButton = byId<HTMLButtonElement>("cancel-station-selection");
const applyStationUpgradeButton = byId<HTMLButtonElement>("apply-station-upgrade");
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
const trackAngleBox = byId<HTMLDivElement>("track-angle-box");
const trackAngleLabel = byId<HTMLElement>("track-angle-label");
const trackAngleSlider = byId<HTMLInputElement>("track-angle-slider");
const trackAngleOptionsContainer = byId<HTMLDivElement>("track-angle-options");
const trackTargetAngleBox = byId<HTMLDivElement>("track-target-angle-box");
const trackTargetAngleLabel = byId<HTMLElement>("track-target-angle-label");
const trackTargetAngleOptionsContainer = byId<HTMLDivElement>("track-target-angle-options");
const surveyPanel = byId<HTMLElement>("survey-panel");
const inspectPanel = byId<HTMLElement>("inspect-panel");
const demolishPanel = byId<HTMLElement>("demolish-panel");
const surveyRadiusInput = byId<HTMLInputElement>("survey-radius");
const surveyRadiusLabel = byId<HTMLElement>("survey-radius-label");
const surveyQuoteCard = byId<HTMLDivElement>("survey-quote");
const cellInfo = byId<HTMLDivElement>("cell-info");
const edgeControls = byId<HTMLDivElement>("edge-controls");
const edgeControlTitle = byId<HTMLElement>("edge-control-title");
const edgeDirectionSelect = byId<HTMLSelectElement>("edge-direction");
const edgePrioritySelect = byId<HTMLSelectElement>("edge-priority");
const statusMessage = byId<HTMLSpanElement>("status-message");
const statusCoordinates = byId<HTMLSpanElement>("status-coordinates");
const statMoney = byId<HTMLElement>("stat-money");
const statDate = byId<HTMLElement>("stat-date");
const statSurvey = byId<HTMLElement>("stat-survey");
const statOperations = byId<HTMLElement>("stat-operations");
const operationsPanel = byId<HTMLElement>("operations-panel");
const newLineButton = byId<HTMLButtonElement>("new-line-button");
const lineList = byId<HTMLDivElement>("line-list");
const lineEditor = byId<HTMLDivElement>("line-editor");
const lineColorDot = byId<HTMLElement>("line-color-dot");
const lineEditorName = byId<HTMLElement>("line-editor-name");
const clearLineButton = byId<HTMLButtonElement>("clear-line-button");
const deleteLineButton = byId<HTMLButtonElement>("delete-line-button");
const lineWaypointList = byId<HTMLOListElement>("line-waypoint-list");
const undoLineWaypointButton = byId<HTMLButtonElement>("undo-line-waypoint");
const lineLoopCheckbox = byId<HTMLInputElement>("line-loop-checkbox");
const lineCompositionSelect = byId<HTMLSelectElement>("line-composition");
const lineTrainCountInput = byId<HTMLInputElement>("line-train-count");
const applyLineServiceButton = byId<HTMLButtonElement>("apply-line-service");
const lineServiceQuote = byId<HTMLDivElement>("line-service-quote");
const platformAssignmentList = byId<HTMLDivElement>("platform-assignment-list");
const toast = byId<HTMLDivElement>("toast");
const saveButton = byId<HTMLButtonElement>("save-button");
const saveModal = byId<HTMLDivElement>("save-modal");
const closeSaveModalButton = byId<HTMLButtonElement>("close-save-modal");
const currentSaveNameInput = byId<HTMLInputElement>("current-save-name");
const quickSaveButton = byId<HTMLButtonElement>("quick-save-button");
const saveAsNewButton = byId<HTMLButtonElement>("save-as-new-button");
const shareSeedButton = byId<HTMLButtonElement>("share-seed-button");
const saveList = byId<HTMLDivElement>("save-list");
const shareCodeInput = byId<HTMLInputElement>("share-code-input");
const applyShareCodeButton = byId<HTMLButtonElement>("apply-share-code");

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
let trackAngleOptions: TrackAngleOption[] = [];
let selectedTrackHeadingDegrees: number | null = null;
let trackAngleDrag: { pointerId: number; nodeId: number } | null = null;
let trackTargetAngleOptions: TrackAngleOption[] = [];
let trackTargetNodeId: number | null = null;
let selectedTargetHeadingDegrees: number | null = null;
let currentQuote: SurveyQuote | null = null;
let currentStationQuote: StationQuote | null = null;
let currentTrackQuote: TrackQuote | null = null;
let currentProbe: ProbeCell | null = null;
let selectedLineId: number | null = null;
let selectedStationId: number | null = null;
let selectedEdgeId: number | null = null;
let lastRunningSpeed = 1;
const keysDown = new Set<string>();
let hoverWorld: { x: number; y: number } | null = null;
let lastQuoteAt = 0;
let lastStationQuoteAt = 0;
let lastTrackQuoteAt = 0;
let lastProbeAt = 0;
let lastSnapshotAt = 0;
let lastFrameAt = performance.now();
let lastStaticOverlaySignature = "";
let lastSavedRevision = -1;
let toastTimer = 0;
let currentSaveId: string | null = null;
let currentSaveName = "我的城市";
let latestSaveRecord: SaveRecord | null = null;
let lastAutosaveAt = performance.now();
let savingPromise: Promise<void> | null = null;
let goalAnnounced = false;
let saveDbPromise: Promise<IDBDatabase> | null = null;

let app: Application;
let worldLayer: Container;
let terrainLayer: Container;
let overlayLayer: Container;
let staticOverlayGraphics: Graphics;
let dynamicOverlayGraphics: Graphics;
let staticOverlayLabels: Container;
let dynamicOverlayLabels: Container;
let waitingCountLayer: Container;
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

let renderRequested = true;
const waitingCountLabels = new Map<number, Text>();
const AUTOSAVE_INTERVAL_MS = 30_000;
const SNAPSHOT_INTERVAL_ACTIVE_MS = 50;
const SNAPSHOT_INTERVAL_IDLE_MS = 120;
const TRACK_ANGLE_HANDLE_RADIUS = 540;

function requestRender(): void {
  renderRequested = true;
}

function updateHud(): void {
  if (!snapshot) {
    return;
  }
  statMoney.textContent = formatMoney(snapshot.money, snapshot.fundsUnlimited);
  const dayWithinMonth = snapshot.gameDay % 30;
  const month = Math.floor(snapshot.gameDay / 30) + 1;
  statDate.textContent = `${month}月${dayWithinMonth + 1}日 ${String(snapshot.gameHour).padStart(2, "0")}:00`;
  statSurvey.textContent = `${(snapshot.survey.coverage * 100).toFixed(1)}%`;
  statOperations.textContent = `${snapshot.stats.trains} 车 · ${snapshot.stats.activePassengers} 客`;
  statusMessage.textContent = snapshot.lastEvent ?? "地图已就绪";
  surveyRadiusLabel.textContent = `${surveyRadiusM} m`;
}

function refreshSnapshot(force = false): void {
  if (!game) {
    return;
  }
  snapshot = JSON.parse(game.snapshot_json()) as GameSnapshot;
  if (
    snapshot.goal.objectives.length > 0 &&
    snapshot.goal.completed &&
    !goalAnnounced
  ) {
    goalAnnounced = true;
    showToast(`场景目标完成：${snapshot.goal.label}`);
  }
  updateHud();
  if (force || simulationSpeed > 0) {
    const staticChanged = redrawOverlay(force);
    if (force || staticChanged) {
      renderInfoPanels();
    }
  }
}

function renderInfoPanels(): void {
  if (!snapshot) {
    return;
  }
  const showStation = activeTool === "station";
  const showTrack = activeTool === "track";
  const showLine = activeTool === "line";
  const showSurvey = activeTool === "survey";
  const showInspect = activeTool === "inspect";
  const showDemolish = activeTool === "demolish";
  stationPanel.hidden = !showStation;
  trackPanel.hidden = !showTrack;
  operationsPanel.hidden = !showLine;
  surveyPanel.hidden = !showSurvey;
  inspectPanel.hidden = !showInspect;
  demolishPanel.hidden = !showDemolish;
  settlementPanel.hidden =
    showStation || showTrack || showLine || showSurvey || showInspect || showDemolish;

  if (showStation) {
    renderStationSelectionState();
    updateStationQuoteCard();
  } else if (showTrack) {
    updateNodeHeadingControl();
    updateTrackAngleUi();
    updateTrackQuoteCard();
  } else if (showLine) {
    renderOperationsPanel();
  } else if (showSurvey) {
    updateSurveyQuoteCard();
  } else if (showInspect) {
    renderCellInfo(currentProbe);
    renderEdgeControls();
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
    description.textContent = "点击地图候选标记或下方列表。";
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
        <small>${(candidate.xM / 1000).toFixed(1)} km · ${(candidate.yM / 1000).toFixed(1)} km · 预计 ${candidate.estimatedPopulation.toLocaleString("zh-CN")} 人</small>
      </span>
      <span class="candidate-score">潜力 ${Math.round(candidate.score * 100)}</span>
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
    description.textContent = "城市随轨道可达性生长。";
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
    : `<p class="note">纯沙盒模式。</p>`;
  const stats = snapshot?.stats;
  const metrics = stats
    ? `
      <div class="summary-grid">
        <div class="summary-item"><strong>${stats.population}</strong><span>人口</span></div>
        <div class="summary-item"><strong>${stats.jobs}</strong><span>岗位</span></div>
        <div class="summary-item"><strong>${stats.buildings}</strong><span>建筑</span></div>
        <div class="summary-item"><strong>${stats.stations}</strong><span>车站</span></div>
        <div class="summary-item"><strong>${stats.lines}</strong><span>线路</span></div>
        <div class="summary-item"><strong>${stats.completedTrips}</strong><span>完成出行</span></div>
      </div>`
    : "";
  candidateList.innerHTML = `
    <p class="note">坐标 ${(settlement.xM / 1000).toFixed(1)} km · ${(settlement.yM / 1000).toFixed(1)} km</p>
    ${metrics}
    <div class="cell-info">${goalsHtml}</div>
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

function distanceToSegment(point: TrackPoint, a: TrackPoint, b: TrackPoint): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const lengthSquared = dx * dx + dy * dy;
  if (lengthSquared <= 1e-9) {
    return Math.hypot(point.x - a.x, point.y - a.y);
  }
  const t = Math.max(
    0,
    Math.min(1, ((point.x - a.x) * dx + (point.y - a.y) * dy) / lengthSquared),
  );
  return Math.hypot(point.x - (a.x + dx * t), point.y - (a.y + dy * t));
}

function findNearestEdge(point: TrackPoint, maxDistanceM = 190): TrackEdge | null {
  if (!snapshot) {
    return null;
  }
  let best: TrackEdge | null = null;
  let bestDistance = maxDistanceM;
  for (const edge of snapshot.trackEdges) {
    const points = edgeCurve(edge);
    if (!points) {
      continue;
    }
    let edgeDistance = Number.POSITIVE_INFINITY;
    for (let index = 0; index < points.length - 1; index += 1) {
      edgeDistance = Math.min(
        edgeDistance,
        distanceToSegment(point, points[index], points[index + 1]),
      );
    }
    if (edgeDistance < bestDistance) {
      bestDistance = edgeDistance;
      best = edge;
    }
  }
  return best;
}

function renderEdgeControls(): void {
  const edge =
    selectedEdgeId === null
      ? undefined
      : snapshot?.trackEdges.find((candidate) => candidate.id === selectedEdgeId);
  edgeControls.hidden = !edge;
  if (!edge) {
    return;
  }
  edgeControlTitle.textContent = `轨道段 #${edge.id} · ${modeLabel(edge.resolvedMode)}`;
  edgeDirectionSelect.value = edge.direction;
  edgePrioritySelect.value = String(edge.priority);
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

function colorNumber(hex: string): number {
  const parsed = Number.parseInt(hex.replace("#", ""), 16);
  return Number.isFinite(parsed) ? parsed : 0xe2553f;
}

function mixOverlayNumber(hash: number, value: number): number {
  hash ^= Math.round(value) | 0;
  return Math.imul(hash, 16777619);
}

function mixOverlayString(hash: number, value: string): number {
  let next = hash;
  for (let index = 0; index < value.length; index += 1) {
    next = mixOverlayNumber(next, value.charCodeAt(index));
  }
  return mixOverlayNumber(next, value.length);
}

function staticOverlaySignatureFor(current: GameSnapshot): string {
  let hash = 2166136261;
  hash = mixOverlayString(hash, current.mapKey);
  hash = mixOverlayNumber(hash, current.seed);
  hash = mixOverlayNumber(hash, current.widthMeters * 100);
  hash = mixOverlayNumber(hash, current.gridSize);
  hash = mixOverlayNumber(hash, activeTool === "track" ? 1 : 0);
  if (current.settlement) {
    hash = mixOverlayNumber(hash, current.settlement.siteId);
    hash = mixOverlayNumber(hash, current.settlement.xM * 100);
    hash = mixOverlayNumber(hash, current.settlement.yM * 100);
    hash = mixOverlayString(hash, current.settlement.label);
  } else {
    hash = mixOverlayNumber(hash, -1);
    for (const candidate of current.candidates) {
      hash = mixOverlayNumber(hash, candidate.id);
      hash = mixOverlayNumber(hash, candidate.xM * 100);
      hash = mixOverlayNumber(hash, candidate.yM * 100);
      hash = mixOverlayString(hash, candidate.label);
    }
  }
  for (const building of current.buildings) {
    hash = mixOverlayNumber(hash, building.id);
    hash = mixOverlayString(hash, building.kind);
    hash = mixOverlayNumber(hash, building.level);
    hash = mixOverlayNumber(hash, building.xM * 100);
    hash = mixOverlayNumber(hash, building.yM * 100);
    hash = mixOverlayNumber(hash, building.residents);
    hash = mixOverlayNumber(hash, building.jobs);
  }
  for (const node of current.trackNodes) {
    hash = mixOverlayNumber(hash, node.id);
    hash = mixOverlayNumber(hash, node.xM * 100);
    hash = mixOverlayNumber(hash, node.yM * 100);
    hash = mixOverlayNumber(hash, node.stationId ?? -1);
  }
  for (const edge of current.trackEdges) {
    hash = mixOverlayNumber(hash, edge.id);
    hash = mixOverlayString(hash, edge.resolvedMode);
    hash = mixOverlayNumber(hash, edge.fromNodeId);
    hash = mixOverlayNumber(hash, edge.toNodeId);
    hash = mixOverlayNumber(hash, edge.control1.x * 100);
    hash = mixOverlayNumber(hash, edge.control1.y * 100);
    hash = mixOverlayNumber(hash, edge.control2.x * 100);
    hash = mixOverlayNumber(hash, edge.control2.y * 100);
    for (const pier of edge.piers) {
      hash = mixOverlayNumber(hash, pier.x * 100);
      hash = mixOverlayNumber(hash, pier.y * 100);
    }
  }
  for (const station of current.stations) {
    hash = mixOverlayNumber(hash, station.id);
    hash = mixOverlayNumber(hash, station.nodeId);
    hash = mixOverlayString(hash, station.name);
    hash = mixOverlayString(hash, station.form);
    hash = mixOverlayNumber(hash, station.platformLengthCars);
    hash = mixOverlayNumber(hash, station.lineCapacity);
    hash = mixOverlayNumber(hash, station.totalTracks);
    hash = mixOverlayNumber(hash, station.terminal ? 1 : 0);
    for (const group of station.platformGroups) {
      hash = mixOverlayNumber(hash, group.id);
      hash = mixOverlayString(hash, group.kind);
      hash = mixOverlayNumber(hash, group.level);
      for (const track of group.tracks) {
        hash = mixOverlayNumber(hash, track);
      }
    }
    for (const assignment of station.assignedLines) {
      hash = mixOverlayNumber(hash, assignment.lineId);
      hash = mixOverlayNumber(hash, assignment.track);
    }
  }
  for (const line of current.lines) {
    hash = mixOverlayNumber(hash, line.id);
    hash = mixOverlayString(hash, line.name);
    hash = mixOverlayString(hash, line.color);
    hash = mixOverlayNumber(hash, line.valid ? 1 : 0);
    hash = mixOverlayNumber(hash, line.closedLoop ? 1 : 0);
    hash = mixOverlayNumber(hash, line.trainCount);
    hash = mixOverlayNumber(hash, line.headwayS * 100);
    hash = mixOverlayString(hash, line.error ?? "");
    for (const waypoint of line.waypoints) {
      hash = mixOverlayNumber(hash, waypoint.nodeId);
      hash = mixOverlayNumber(hash, waypoint.stationId ?? -1);
    }
    for (const id of line.routeNodes) {
      hash = mixOverlayNumber(hash, id);
    }
    for (const id of line.routeEdges) {
      hash = mixOverlayNumber(hash, id);
    }
    for (const id of line.stopStationIds) {
      hash = mixOverlayNumber(hash, id);
    }
  }
  return `${current.buildings.length}:${current.trackNodes.length}:${current.trackEdges.length}:${current.stations.length}:${current.lines.length}:${hash >>> 0}`;
}

function redrawStaticOverlay(force = false): boolean {
  if (!staticOverlayGraphics || !staticOverlayLabels || !snapshot) {
    return false;
  }
  const signature = staticOverlaySignatureFor(snapshot);
  if (!force && signature === lastStaticOverlaySignature) {
    return false;
  }
  lastStaticOverlaySignature = signature;
  staticOverlayGraphics.clear();
  staticOverlayLabels.removeChildren().forEach((child) => child.destroy());

  if (snapshot.settlement) {
    const buildingColours: Record<Building["kind"], number> = {
      residential: 0xefd089,
      workplace: 0x7898b2,
      mall: 0xe78063,
      hospital: 0x76b9a9,
    };
    for (const building of snapshot.buildings) {
      const half = 58 + building.level * 22;
      staticOverlayGraphics
        .rect(building.xM - half, building.yM - half, half * 2, half * 2)
        .fill({ color: buildingColours[building.kind], alpha: 0.95 })
        .stroke({ color: 0xffffff, width: 18, alpha: 0.72 });
      if (building.kind === "hospital") {
        staticOverlayGraphics
          .rect(building.xM - 22, building.yM - 68, 44, 136)
          .fill({ color: 0xffffff, alpha: 0.92 });
        staticOverlayGraphics
          .rect(building.xM - 68, building.yM - 22, 136, 44)
          .fill({ color: 0xffffff, alpha: 0.92 });
      }
    }
  }

  const edgeById = new Map<number, TrackEdge>();
  for (const edge of snapshot.trackEdges) {
    edgeById.set(edge.id, edge);
    const points = edgeCurve(edge);
    if (!points) {
      continue;
    }
    if (edge.resolvedMode === "tunnel") {
      strokePolyline(staticOverlayGraphics, points, 0x625987, 62, 0.96, true);
      strokePolyline(staticOverlayGraphics, points, 0xe9e4f4, 16, 0.48, true);
    } else if (edge.resolvedMode === "elevated") {
      strokePolyline(staticOverlayGraphics, points, 0x8f5b28, 74, 0.95);
      strokePolyline(staticOverlayGraphics, points, 0xdda14b, 48, 1);
    } else {
      strokePolyline(staticOverlayGraphics, points, 0x101a20, 70, 0.92);
      strokePolyline(staticOverlayGraphics, points, 0x344852, 42, 1);
    }
    for (const pier of edge.piers) {
      staticOverlayGraphics
        .circle(pier.x, pier.y, 72)
        .fill({ color: 0xf6efe0, alpha: 0.98 })
        .stroke({ color: 0xa3682f, width: 24, alpha: 0.95 });
    }
  }

  for (const line of snapshot.lines) {
    if (!line.valid) {
      continue;
    }
    const lineColour = colorNumber(line.color);
    for (const edgeId of line.routeEdges) {
      const edge = edgeById.get(edgeId);
      if (!edge) {
        continue;
      }
      const points = edgeCurve(edge);
      if (!points) {
        continue;
      }
      strokePolyline(staticOverlayGraphics, points, 0xffffff, 42, 0.72);
      strokePolyline(staticOverlayGraphics, points, lineColour, 27, 0.96);
    }
  }

  const stationById = new Map<number, Station>();
  for (const station of snapshot.stations) {
    stationById.set(station.id, station);
  }
  const routedNodeIds = new Set<number>();
  for (const line of snapshot.lines) {
    if (line.valid) {
      for (const nodeId of line.routeNodes) {
        routedNodeIds.add(nodeId);
      }
    }
  }
  const degree = new Map<number, number>();
  for (const edge of snapshot.trackEdges) {
    degree.set(edge.fromNodeId, (degree.get(edge.fromNodeId) ?? 0) + 1);
    degree.set(edge.toNodeId, (degree.get(edge.toNodeId) ?? 0) + 1);
  }
  for (const node of snapshot.trackNodes) {
    const station = node.stationId === null ? undefined : stationById.get(node.stationId);
    if (!station && routedNodeIds.has(node.id) && activeTool !== "track") {
      continue;
    }
    if (station) {
      const formColour =
        station.form === "ground" ? 0x1e7f78 : station.form === "elevated" ? 0xd08936 : 0x625987;
      staticOverlayGraphics
        .circle(node.xM, node.yM, 185)
        .fill({ color: 0xf8f4e9, alpha: 0.98 })
        .stroke({ color: formColour, width: 58, alpha: 0.98 });
      staticOverlayGraphics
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
      staticOverlayLabels.addChild(label);
    } else {
      const junction = (degree.get(node.id) ?? 0) >= 3;
      staticOverlayGraphics
        .circle(node.xM, node.yM, junction ? 105 : 72)
        .fill({ color: junction ? 0xe2553f : 0x17252c, alpha: 0.98 })
        .stroke({ color: 0xf8f4e9, width: 24, alpha: 0.95 });
    }
  }

  if (!snapshot.settlement) {
    for (const [index, candidate] of snapshot.candidates.entries()) {
      staticOverlayGraphics
        .circle(candidate.xM, candidate.yM, 185)
        .fill({ color: 0xf6f0df, alpha: 0.96 })
        .stroke({ width: 44, color: 0xe2553f, alpha: 0.96 });
      staticOverlayGraphics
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
      staticOverlayLabels.addChild(label);
    }
  } else {
    const site = snapshot.settlement;
    staticOverlayGraphics
      .circle(site.xM, site.yM, 150)
      .stroke({ color: 0x1e7f78, width: 34, alpha: 0.55 });
  }
  return true;
}

function redrawDynamicOverlay(): void {
  if (!dynamicOverlayGraphics || !dynamicOverlayLabels || !snapshot) {
    return;
  }
  dynamicOverlayGraphics.clear();
  dynamicOverlayLabels.removeChildren().forEach((child) => child.destroy());

  const stationById = new Map<number, Station>();
  for (const station of snapshot.stations) {
    stationById.set(station.id, station);
  }

  if (activeTool === "inspect" && selectedEdgeId !== null) {
    const selected = snapshot.trackEdges.find((edge) => edge.id === selectedEdgeId);
    const points = selected ? edgeCurve(selected) : null;
    if (points) {
      strokePolyline(dynamicOverlayGraphics, points, 0xf8f4e9, 124, 0.72);
      strokePolyline(dynamicOverlayGraphics, points, 0xe2553f, 54, 0.96);
    }
  }

  if (activeTool === "track" && trackStartNodeId !== null) {
    const startNode = snapshot.trackNodes.find((node) => node.id === trackStartNodeId);
    if (startNode) {
      dynamicOverlayGraphics
        .circle(startNode.xM, startNode.yM, 290)
        .stroke({ color: 0xe2553f, width: 42, alpha: 0.94 });
    }
  }

  if (
    activeTool === "track" &&
    trackStartNodeId !== null &&
    selectedTrackHeadingDegrees !== null
  ) {
    const sourceNode = snapshot.trackNodes.find((node) => node.id === trackStartNodeId);
    if (sourceNode) {
      drawSourceAngleHandle(sourceNode, selectedTrackHeadingDegrees, 0x19736d);
    }
  }
  if (
    activeTool === "track" &&
    trackTargetNodeId !== null &&
    trackTargetAngleOptions.length > 0
  ) {
    const targetNode = snapshot.trackNodes.find((node) => node.id === trackTargetNodeId);
    if (targetNode) {
      drawAngleHandles(
        targetNode,
        trackTargetAngleOptions,
        selectedTargetHeadingDegrees,
        0xc9412f,
      );
    }
  }

  if (activeTool === "station") {
    const station =
      selectedStationId !== null
        ? snapshot.stations.find((candidate) => candidate.id === selectedStationId)
        : hoverWorld
          ? findNearestStation(hoverWorld)
          : null;
    if (station) {
      const node = snapshot.trackNodes.find((candidate) => candidate.id === station.nodeId);
      if (node) {
        dynamicOverlayGraphics
          .circle(node.xM, node.yM, 330)
          .stroke({ color: 0x19736d, width: 54, alpha: 0.94 });
      }
    }
  }

  const demolitionTarget =
    activeTool === "demolish" && hoverWorld ? findDemolitionTarget(hoverWorld) : null;
  if (demolitionTarget) {
    if (demolitionTarget.kind === "edge") {
      const edge = snapshot.trackEdges.find((candidate) => candidate.id === demolitionTarget.id);
      const points = edge ? edgeCurve(edge) : null;
      if (points) {
        strokePolyline(dynamicOverlayGraphics, points, 0xf8f4e9, 126, 0.7);
        strokePolyline(dynamicOverlayGraphics, points, 0xc9412f, 56, 0.96);
      }
    } else {
      const node = snapshot.trackNodes.find(
        (candidate) => candidate.id === demolitionTarget.nodeId,
      );
      if (node) {
        dynamicOverlayGraphics
          .circle(node.xM, node.yM, 330)
          .stroke({ color: 0xc9412f, width: 58, alpha: 0.94 });
      }
    }
  }

  if (activeTool === "line" && hoverWorld) {
    const node = nearestTrackNode(hoverWorld, 380);
    if (node) {
      const line = snapshot.lines.find((candidate) => candidate.id === selectedLineId);
      dynamicOverlayGraphics
        .circle(node.xM, node.yM, 330)
        .stroke({ color: line ? colorNumber(line.color) : 0xe2553f, width: 48, alpha: 0.9 });
    }
  }

  for (const train of snapshot.trains) {
    const line = snapshot.lines.find((candidate) => candidate.id === train.lineId);
    const trainColour = line ? colorNumber(line.color) : 0x17252c;
    dynamicOverlayGraphics
      .circle(train.xM, train.yM, 145)
      .fill({ color: trainColour, alpha: 0.98 })
      .stroke({ color: 0xffffff, width: 34, alpha: 0.96 });
    dynamicOverlayGraphics
      .circle(train.xM, train.yM, 70)
      .fill({ color: 0xf8f4e9, alpha: 0.96 });
    if (train.blocked) {
      dynamicOverlayGraphics
        .circle(train.xM, train.yM, 205)
        .stroke({ color: 0xe2553f, width: 28, alpha: 0.88 });
    }
  }

  const waitingByStation = new Map<number, number>();
  const pedestrianStride = Math.max(1, Math.ceil(snapshot.passengers.length / 64));
  for (const passenger of snapshot.passengers) {
    if (passenger.state.type === "onTrain") {
      continue;
    }
    if (
      (passenger.state.type === "waiting" || passenger.state.type === "transferring") &&
      passenger.state.station_id !== undefined
    ) {
      waitingByStation.set(
        passenger.state.station_id,
        (waitingByStation.get(passenger.state.station_id) ?? 0) + 1,
      );
      continue;
    }
    if (passenger.id % pedestrianStride !== 0) {
      continue;
    }
    dynamicOverlayGraphics
      .circle(passenger.xM, passenger.yM, 36)
      .fill({ color: 0xf8f4e9, alpha: 0.95 })
      .stroke({ color: 0x17252c, width: 14, alpha: 0.72 });
  }
  const activeWaitingLabels = new Set<number>();
  for (const [stationId, count] of waitingByStation) {
    const station = stationById.get(stationId);
    if (!station) {
      continue;
    }
    const visibleDots = Math.min(count, 8);
    for (let index = 0; index < visibleDots; index += 1) {
      const angle = (index / 8) * Math.PI * 2 - Math.PI / 2;
      dynamicOverlayGraphics
        .circle(
          station.xM + Math.cos(angle) * 285,
          station.yM + Math.sin(angle) * 285,
          48,
        )
        .fill({ color: 0xf8f4e9, alpha: 0.96 })
        .stroke({ color: 0x17252c, width: 18, alpha: 0.78 });
    }
    if (count > 8) {
      let label = waitingCountLabels.get(stationId);
      if (!label) {
        label = new Text({
          text: `${count} 人候车`,
          style: {
            fontFamily: "Segoe UI, sans-serif",
            fontSize: 118,
            fontWeight: "700",
            fill: 0x17252c,
            stroke: { color: 0xf8f4e9, width: 24 },
          },
        });
        label.anchor.set(0.5, 0);
        waitingCountLayer.addChild(label);
        waitingCountLabels.set(stationId, label);
      } else if (label.text !== `${count} 人候车`) {
        label.text = `${count} 人候车`;
      }
      label.position.set(station.xM, station.yM + 350);
      label.visible = true;
      activeWaitingLabels.add(stationId);
    }
  }
  for (const [stationId, label] of waitingCountLabels) {
    if (!activeWaitingLabels.has(stationId)) {
      label.visible = false;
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
    strokePolyline(dynamicOverlayGraphics, previewPoints, 0xffffff, 112, 0.78);
    strokePolyline(dynamicOverlayGraphics, previewPoints, previewColour, 68, 0.94);
    dynamicOverlayGraphics
      .circle(currentTrackQuote.to.x, currentTrackQuote.to.y, 115)
      .fill({ color: previewColour, alpha: 0.94 })
      .stroke({ color: 0xffffff, width: 28, alpha: 0.9 });
  }

  if (!snapshot.settlement && hoverWorld) {
    for (const candidate of snapshot.candidates) {
      if (Math.hypot(hoverWorld.x - candidate.xM, hoverWorld.y - candidate.yM) < 420) {
        dynamicOverlayGraphics
          .circle(candidate.xM, candidate.yM, 235)
          .stroke({ width: 58, color: 0xe2553f, alpha: 0.96 });
      }
    }
  }

  if (activeTool === "station" && hoverWorld && currentStationQuote) {
    const good = currentStationQuote.valid && currentStationQuote.affordable;
    dynamicOverlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, currentStationQuote.footprintRadiusM)
      .fill({ color: good ? 0x1e9a8c : 0xe2553f, alpha: 0.12 })
      .stroke({ color: good ? 0x1e9a8c : 0xe2553f, width: 48, alpha: 0.9 });
    dynamicOverlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, 82)
      .fill({ color: good ? 0x1e9a8c : 0xe2553f, alpha: 0.94 });
  }

  if (activeTool === "survey" && hoverWorld) {
    dynamicOverlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, surveyRadiusM)
      .fill({ color: 0xe2553f, alpha: 0.075 })
      .stroke({ width: 46, color: 0xe2553f, alpha: 0.86 });
    dynamicOverlayGraphics
      .circle(hoverWorld.x, hoverWorld.y, 58)
      .fill({ color: 0xe2553f, alpha: 0.95 });
  }
}

function redrawOverlay(forceStatic = false): boolean {
  if (!snapshot || !staticOverlayGraphics || !dynamicOverlayGraphics) {
    return false;
  }
  const staticChanged = redrawStaticOverlay(forceStatic);
  redrawDynamicOverlay();
  requestRender();
  return staticChanged;
}

function applyCamera(): void {
  if (!worldLayer) {
    return;
  }
  if (snapshot) {
    const mapPixels = snapshot.widthMeters * camera.scale;
    const visibleMargin = 140;
    camera.x = Math.min(
      window.innerWidth - visibleMargin,
      Math.max(visibleMargin - mapPixels, camera.x),
    );
    camera.y = Math.min(
      window.innerHeight - visibleMargin,
      Math.max(visibleMargin - mapPixels, camera.y),
    );
  }
  worldLayer.position.set(camera.x, camera.y);
  worldLayer.scale.set(camera.scale);
  canvasHost.dataset.cameraX = String(Math.round(camera.x));
  canvasHost.dataset.cameraY = String(Math.round(camera.y));
  requestRender();
}

function fitMap(): void {
  if (!snapshot) {
    return;
  }
  const mobile = window.innerWidth <= 760;
  const left = mobile ? 8 : 88;
  const right = mobile ? 8 : 332;
  const top = mobile ? 126 : 96;
  const bottom = mobile ? Math.ceil(window.innerHeight * 0.36 + 100) : 56;
  const availableWidth = Math.max(mobile ? 160 : 220, window.innerWidth - left - right);
  const availableHeight = Math.max(mobile ? 140 : 220, window.innerHeight - top - bottom);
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
  const sourceCanvas = document.createElement("canvas");
  sourceCanvas.width = size;
  sourceCanvas.height = size;
  const sourceContext = sourceCanvas.getContext("2d");
  if (!sourceContext) {
    throw new Error("浏览器无法创建 2D 画布");
  }
  sourceContext.putImageData(
    new ImageData(new Uint8ClampedArray(pixels), size, size),
    0,
    0,
  );

  const outputSize = Math.min(2048, Math.max(1024, size * 3));
  const smoothCanvas = document.createElement("canvas");
  smoothCanvas.width = outputSize;
  smoothCanvas.height = outputSize;
  const smoothContext = smoothCanvas.getContext("2d");
  if (!smoothContext) {
    throw new Error("浏览器无法创建平滑地形画布");
  }
  smoothContext.imageSmoothingEnabled = true;
  smoothContext.imageSmoothingQuality = "high";
  smoothContext.drawImage(sourceCanvas, 0, 0, outputSize, outputSize);

  const texture = Texture.from(smoothCanvas);
  texture.source.scaleMode = "linear";
  texture.source.autoGenerateMipmaps = true;
  const previousTexture = mapSprite?.texture;
  if (!mapSprite) {
    mapSprite = new Sprite(texture);
    terrainLayer.addChild(mapSprite);
  } else {
    mapSprite.texture = texture;
  }
  if (previousTexture && previousTexture !== texture) {
    previousTexture.destroy(true);
  }
  mapSprite.position.set(0, 0);
  mapSprite.width = snapshot.widthMeters;
  mapSprite.height = snapshot.widthMeters;
  requestRender();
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
  if (tool === "line") {
    ensureLineForEditing();
  }
  currentQuote = null;
  currentStationQuote = null;
  currentTrackQuote = null;
  if (tool !== "track") {
    trackStartNodeId = null;
    trackAngleDrag = null;
    trackAngleOptions = [];
    selectedTrackHeadingDegrees = null;
    trackTargetAngleOptions = [];
    trackTargetNodeId = null;
    selectedTargetHeadingDegrees = null;
    updateTrackAngleUi();
  }
  if (tool !== "station") {
    selectedStationId = null;
    stationSelection.hidden = true;
    applyStationUpgradeButton.hidden = true;
  }
  syncToolButtons();
  if (tool !== "inspect") {
    currentProbe = null;
    selectedEdgeId = null;
  }
  renderInfoPanels();
  redrawOverlay();
  if (tool === "survey") {
    updateSurveyQuoteCard();
  } else if (tool === "station" && (selectedStationId !== null || hoverWorld)) {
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
  if (speed > 0) {
    lastRunningSpeed = speed;
  }
  simulationSpeed = speed;
  document.querySelectorAll<HTMLButtonElement>("#speed-controls button").forEach((button) => {
    button.classList.toggle("active", Number(button.dataset.speed) === speed);
  });
}

function togglePause(): void {
  if (!snapshot) {
    return;
  }
  setSpeed(simulationSpeed === 0 ? lastRunningSpeed || 1 : 0);
}

function updateCursor(): void {
  if (!app) {
    return;
  }
  if (trackAngleDrag) {
    app.canvas.style.cursor = "grabbing";
  } else if (panState) {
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
    game.survey_circle_json(hoverWorld.x, hoverWorld.y, surveyRadiusM);
    geologyPixels = null;
    currentQuote = null;
    if (viewMode === "geology") {
      applyCurrentTerrain();
    }
    refreshSnapshot(true);
    updateSurveyQuoteCard();
    requestQuote(performance.now() + 1000);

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
  if (trackAngleDrag) {
    updateSourceAngleDrag(screenToWorld(event.clientX, event.clientY));
    return;
  }
  if (!snapshot) {
    return;
  }
  const world = screenToWorld(event.clientX, event.clientY);
  hoverWorld = world;
  if (activeTool === "track") {
    app.canvas.style.cursor = isOverSourceAngleHandle(world) ? "grab" : "crosshair";
  }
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
    activeTool === "line" ||
    activeTool === "demolish" ||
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
    const hitStation = findNearestStation(world);
    if (hitStation) {
      selectStationForUpgrade(hitStation.id);
    } else if (selectedStationId !== null) {
      clearStationSelection();
    } else {
      buildStationAtCursor();
    }
  } else if (activeTool === "track") {
    if (!startSourceAngleDrag(world, event)) {
      performTrackClick();
    }
  } else if (activeTool === "line") {
    addLineWaypointAtCursor();
  } else if (activeTool === "survey") {
    performSurvey();
  } else if (activeTool === "inspect") {
    selectedEdgeId = findNearestEdge(world)?.id ?? null;
    renderEdgeControls();
    requestProbe(true);
    redrawOverlay();
  } else if (activeTool === "demolish") {
    demolishAtCursor();
  }
}

function onPointerUp(event: PointerEvent): void {
  if (trackAngleDrag && trackAngleDrag.pointerId === event.pointerId) {
    trackAngleDrag = null;
    if (app.canvas.hasPointerCapture(event.pointerId)) {
      app.canvas.releasePointerCapture(event.pointerId);
    }
    updateCursor();
    requestTrackQuote(true);
    return;
  }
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

const SAVE_DB_NAME = "swiftmetro-saves";
const SAVE_STORE_NAME = "saves";

function openSaveDb(): Promise<IDBDatabase> {
  if (saveDbPromise) {
    return saveDbPromise;
  }
  saveDbPromise = new Promise((resolve, reject) => {
    const request = indexedDB.open(SAVE_DB_NAME, 1);
    request.onupgradeneeded = () => {
      const database = request.result;
      if (!database.objectStoreNames.contains(SAVE_STORE_NAME)) {
        database.createObjectStore(SAVE_STORE_NAME, { keyPath: "id" });
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("无法打开存档数据库"));
  });
  return saveDbPromise;
}

function requestResult<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("IndexedDB 请求失败"));
  });
}

async function readSaves(): Promise<SaveRecord[]> {
  const database = await openSaveDb();
  const transaction = database.transaction(SAVE_STORE_NAME, "readonly");
  const records = await requestResult(
    transaction.objectStore(SAVE_STORE_NAME).getAll() as IDBRequest<SaveRecord[]>,
  );
  return records.sort((a, b) => b.savedAt - a.savedAt);
}

function updateMainMenuContinue(records: SaveRecord[]): void {
  latestSaveRecord = records[0] ?? null;
  continueGameButton.disabled = latestSaveRecord === null;
  continueSaveLabel.textContent = latestSaveRecord
    ? `${latestSaveRecord.name} · 第 ${latestSaveRecord.gameDay + 1} 日`
    : "暂无存档";
}

async function refreshMainMenu(): Promise<void> {
  try {
    updateMainMenuContinue(await readSaves());
  } catch {
    updateMainMenuContinue([]);
  }
}

function showMainMenu(): void {
  mainMenu.hidden = false;
  void refreshMainMenu();
}

function hideMainMenu(): void {
  mainMenu.hidden = true;
}

async function returnToMainMenu(): Promise<void> {
  if (!game || !snapshot) {
    showMainMenu();
    return;
  }
  keysDown.clear();
  setSpeed(0);
  refreshSnapshot(false);
  trackAngleDrag = null;
  currentQuote = null;
  currentStationQuote = null;
  currentTrackQuote = null;
  currentProbe = null;
  hoverWorld = null;
  updateCursor();
  if (snapshot.settlement || currentSaveId) {
    await saveCurrentToSlot(false, true);
  }
  showMainMenu();
}
async function putSave(record: SaveRecord): Promise<void> {
  const database = await openSaveDb();
  const transaction = database.transaction(SAVE_STORE_NAME, "readwrite");
  await requestResult(transaction.objectStore(SAVE_STORE_NAME).put(record));
}

async function deleteSaveRecord(id: string): Promise<void> {
  const database = await openSaveDb();
  const transaction = database.transaction(SAVE_STORE_NAME, "readwrite");
  await requestResult(transaction.objectStore(SAVE_STORE_NAME).delete(id));
}

function saveConfigurationText(): string | null {
  if (!snapshot) {
    return null;
  }
  return JSON.stringify(
    {
      seed: snapshot.seed,
      mapKey: snapshot.mapKey,
      budgetMode: snapshot.budgetMode,
      goalKey: snapshot.goal.key,
    },
    null,
    2,
  );
}

async function saveCurrentToSlot(createNew: boolean, silent = false): Promise<void> {
  if (!game || !snapshot) {
    if (!silent) {
      showToast("当前没有可保存的城市", "error");
    }
    return;
  }
  if (!createNew && silent && snapshot.revision === lastSavedRevision) {
    return;
  }
  if (savingPromise) {
    await savingPromise;
    return;
  }
  savingPromise = (async () => {
    const enteredName = currentSaveNameInput.value.trim();
    const baseName = enteredName || currentSaveName || snapshot.mapLabel;
    const name = createNew && currentSaveId ? `${baseName} · 副本` : baseName;
    const id =
      createNew || currentSaveId === null
        ? `save-${Date.now()}-${Math.floor(Math.random() * 1_000_000)}`
        : currentSaveId;
    const savedRevision = snapshot!.revision;
    const raw = game!.save_bytes();
    const bytes = raw.buffer.slice(
      raw.byteOffset,
      raw.byteOffset + raw.byteLength,
    ) as ArrayBuffer;
    const record: SaveRecord = {
      id,
      name,
      savedAt: Date.now(),
      seed: snapshot!.seed,
      mapKey: snapshot!.mapKey,
      mapLabel: snapshot!.mapLabel,
      gameDay: snapshot!.gameDay,
      population: snapshot!.stats.population,
      money: snapshot!.money,
      fundsUnlimited: snapshot!.fundsUnlimited,
      bytes,
    };
    await putSave(record);
    latestSaveRecord = record;
    continueGameButton.disabled = false;
    continueSaveLabel.textContent = `${record.name} · 第 ${record.gameDay + 1} 日`;
    currentSaveId = id;
    currentSaveName = name;
    currentSaveNameInput.value = name;
    lastAutosaveAt = performance.now();
    lastSavedRevision = savedRevision;
    if (!saveModal.hidden) {
      await renderSaveList();
    }
    if (!silent) {
      showToast(`已保存“${name}”`);
    }
  })();
  try {
    await savingPromise;
  } catch (error) {
    if (!silent) {
      showToast(`保存失败：${errorMessage(error)}`, "error");
    }
  } finally {
    savingPromise = null;
  }
}

async function loadSaveRecord(record: SaveRecord): Promise<void> {
  try {
    const loaded = SwiftMetroGame.load(new Uint8Array(record.bytes));
    if (game) {
      game.free();
    }
    game = loaded;
    snapshot = JSON.parse(game.snapshot_json()) as GameSnapshot;
    hideMainMenu();
    surfacePixels = null;
    geologyPixels = null;
    currentQuote = null;
    currentStationQuote = null;
    currentTrackQuote = null;
    trackStartNodeId = null;
    trackAngleDrag = null;
    selectedStationId = null;
    selectedLineId = null;
    selectedEdgeId = null;
    currentProbe = null;
    hoverWorld = null;
    simulationCarry = 0;
    lastStaticOverlaySignature = "";
    viewMode = "surface";
    trackMode = "auto";
    currentSaveId = record.id;
    currentSaveName = record.name;
    latestSaveRecord = record;
    currentSaveNameInput.value = record.name;
    goalAnnounced = snapshot.goal.completed;
    document.querySelectorAll<HTMLButtonElement>("#view-controls button").forEach((button) => {
      button.classList.toggle("active", button.dataset.view === "surface");
    });
    document.querySelectorAll<HTMLButtonElement>("#track-modes button").forEach((button) => {
      button.classList.toggle("active", button.dataset.mode === "auto");
    });
    setSpeed(0);
    fitMap();
    applyCurrentTerrain();
    refreshSnapshot(true);
    setTool(snapshot.lines.length > 0 ? "line" : "inspect");
    closeSaveModal();
    lastAutosaveAt = performance.now();
    lastSavedRevision = snapshot.revision;
    showToast(`已读取存档“${record.name}”`);
  } catch (error) {
    showToast(`读取失败：${errorMessage(error)}`, "error");
  }
}

async function renderSaveList(): Promise<void> {
  try {
    const records = await readSaves();
    updateMainMenuContinue(records);
    saveList.replaceChildren();
    if (records.length === 0) {
      saveList.innerHTML = `<p class="muted">还没有本地存档。完成聚落选址后会自动创建。</p>`;
      return;
    }
    for (const record of records) {
      const row = document.createElement("div");
      row.className = `save-item${record.id === currentSaveId ? " current" : ""}`;
      const savedAt = new Date(record.savedAt).toLocaleString("zh-CN", {
        hour12: false,
      });
      const money = record.fundsUnlimited ? "∞" : formatMoney(record.money, false);
      const info = document.createElement("div");
      info.innerHTML = `
        <strong>${escapeHtml(record.name)}${record.id === currentSaveId ? " · 当前" : ""}</strong>
        <small>${escapeHtml(record.mapLabel)} · 种子 ${record.seed} · 第 ${record.gameDay + 1} 日<br />人口 ${record.population} · 资金 ${money} · ${savedAt}</small>
      `;
      const actions = document.createElement("div");
      actions.className = "save-actions";
      const loadButton = document.createElement("button");
      loadButton.type = "button";
      loadButton.textContent = "读取";
      loadButton.addEventListener("click", () => void loadSaveRecord(record));
      const deleteButton = document.createElement("button");
      deleteButton.type = "button";
      deleteButton.className = "danger";
      deleteButton.textContent = "删除";
      deleteButton.addEventListener("click", () => {
        if (!window.confirm(`确认删除存档“${record.name}”吗？`)) {
          return;
        }
        void deleteSaveRecord(record.id).then(async () => {
          if (currentSaveId === record.id) {
            currentSaveId = null;
          }
          await renderSaveList();
          showToast("存档已删除");
        });
      });
      actions.append(loadButton, deleteButton);
      row.append(info, actions);
      saveList.append(row);
    }
  } catch (error) {
    saveList.innerHTML = `<p class="hint">无法读取浏览器存档：${escapeHtml(errorMessage(error))}</p>`;
  }
}

function openSaveModal(): void {
  currentSaveNameInput.value = currentSaveName;
  saveModal.hidden = false;
  void renderSaveList();
}

function closeSaveModal(): void {
  saveModal.hidden = true;
}

async function copySeedConfiguration(): Promise<void> {
  const text = saveConfigurationText();
  if (!text) {
    return;
  }
  try {
    await navigator.clipboard.writeText(text);
    showToast("种子配置已复制到剪贴板");
  } catch {
    showToast(`无法访问剪贴板，配置为：${text.replaceAll("\n", " ")}`, "error");
  }
}

function applyShareCode(): void {
  try {
    const parsed = JSON.parse(shareCodeInput.value) as {
      seed?: number;
      mapKey?: string;
      budgetMode?: string;
      goalKey?: string;
    };
    if (Number.isFinite(parsed.seed)) {
      seedInput.value = String(parsed.seed);
    }
    if (parsed.mapKey === "local" || parsed.mapKey === "metro") {
      const input = document.querySelector<HTMLInputElement>(
        `input[name="map"][value="${parsed.mapKey}"]`,
      );
      if (input) {
        input.checked = true;
      }
    }
    if (parsed.budgetMode === "budget" || parsed.budgetMode === "unlimited") {
      const input = document.querySelector<HTMLInputElement>(
        `input[name="budget"][value="${parsed.budgetMode}"]`,
      );
      if (input) {
        input.checked = true;
      }
    }
    if (parsed.goalKey && rules.goals[parsed.goalKey]) {
      goalSelect.value = parsed.goalKey;
    }
    shareCodeInput.value = "";
    showToast("已应用种子配置");
  } catch (error) {
    showToast(`分享码无效：${errorMessage(error)}`, "error");
  }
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
    if (game && currentSaveId) {
      await saveCurrentToSlot(false, true);
    }
    const nextGame = new SwiftMetroGame(seed, mapKey, budgetMode, goalKey);
    if (game) {
      game.free();
    }
    game = nextGame;
    snapshot = JSON.parse(game.snapshot_json()) as GameSnapshot;
    hideMainMenu();
    surfacePixels = null;
    geologyPixels = null;
    currentQuote = null;
    currentStationQuote = null;
    currentTrackQuote = null;
    trackStartNodeId = null;
    trackAngleDrag = null;
    selectedStationId = null;
    selectedLineId = null;
    selectedEdgeId = null;
    currentProbe = null;
    hoverWorld = null;
    simulationCarry = 0;
    lastStaticOverlaySignature = "";
    viewMode = "surface";
    trackMode = "auto";
    currentSaveId = null;
    currentSaveName = `${snapshot.mapLabel} ${snapshot.seed}`;
    currentSaveNameInput.value = currentSaveName;
    goalAnnounced = false;
    lastAutosaveAt = performance.now();
    lastSavedRevision = snapshot.revision;
    document.querySelectorAll<HTMLButtonElement>("#view-controls button").forEach((button) => {
      button.classList.toggle("active", button.dataset.view === "surface");
    });
    document.querySelectorAll<HTMLButtonElement>("#track-modes button").forEach((button) => {
      button.classList.toggle("active", button.dataset.mode === "auto");
    });
    setSpeed(0);
    fitMap();
    applyCurrentTerrain();
    refreshSnapshot(true);
    setTool(snapshot.settlement ? "inspect" : "settle");
    closeNewGameModal();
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
  byId<HTMLButtonElement>("main-menu-button").addEventListener("click", () => {
    void returnToMainMenu();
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

  trackAngleSlider.addEventListener("input", () => {
    if (selectedTrackHeadingDegrees === null) {
      return;
    }
    selectedTrackHeadingDegrees = Number(trackAngleSlider.value);
    updateTrackAngleUi();
    requestTrackQuote(true);
    redrawOverlay();
  });

  newLineButton.addEventListener("click", createNewLine);
  deleteLineButton.addEventListener("click", deleteSelectedLine);
  clearLineButton.addEventListener("click", () => {
    if (!game || selectedLineId === null) {
      return;
    }
    try {
      game.clear_line_json(selectedLineId);
      refreshSnapshot(true);
      renderOperationsPanel();
      redrawOverlay();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  });
  undoLineWaypointButton.addEventListener("click", () => {
    if (!game || selectedLineId === null) {
      return;
    }
    try {
      game.remove_last_line_waypoint_json(selectedLineId);
      refreshSnapshot(true);
      renderOperationsPanel();
      redrawOverlay();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  });
  lineLoopCheckbox.addEventListener("change", () => {
    if (!game || selectedLineId === null) {
      return;
    }
    try {
      game.set_line_loop_json(selectedLineId, lineLoopCheckbox.checked);
      refreshSnapshot(true);
      renderOperationsPanel();
      redrawOverlay();
    } catch (error) {
      lineLoopCheckbox.checked = !lineLoopCheckbox.checked;
      showToast(errorMessage(error), "error");
    }
  });
  applyLineServiceButton.addEventListener("click", applyLineService);
  applyStationUpgradeButton.addEventListener("click", applyStationUpgrade);
  cancelStationSelectionButton.addEventListener("click", clearStationSelection);
  edgeDirectionSelect.addEventListener("change", () => {
    if (!game || selectedEdgeId === null) {
      return;
    }
    try {
      game.set_edge_direction(selectedEdgeId, edgeDirectionSelect.value);
      refreshSnapshot(true);
      renderEdgeControls();
      redrawOverlay();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  });
  edgePrioritySelect.addEventListener("change", () => {
    if (!game || selectedEdgeId === null) {
      return;
    }
    try {
      game.set_edge_priority(selectedEdgeId, Number(edgePrioritySelect.value));
      refreshSnapshot(true);
      renderEdgeControls();
      redrawOverlay();
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  });

  saveButton.addEventListener("click", openSaveModal);
  closeSaveModalButton.addEventListener("click", closeSaveModal);
  quickSaveButton.addEventListener("click", () => void saveCurrentToSlot(false));
  saveAsNewButton.addEventListener("click", () => void saveCurrentToSlot(true));
  shareSeedButton.addEventListener("click", () => void copySeedConfiguration());
  currentSaveNameInput.addEventListener("input", () => {
    currentSaveName = currentSaveNameInput.value;
  });
  applyShareCodeButton.addEventListener("click", applyShareCode);
  menuNewGameButton.addEventListener("click", openNewGameModal);
  menuLoadGameButton.addEventListener("click", openSaveModal);
  continueGameButton.addEventListener("click", () => {
    if (latestSaveRecord) {
      void loadSaveRecord(latestSaveRecord);
    }
  });

  window.addEventListener("resize", fitMap);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("blur", () => keysDown.clear());
  window.addEventListener("keyup", (event) => {
    keysDown.delete(event.key.toLowerCase());
  });
  window.addEventListener("keydown", (event) => {
    const key = event.key.toLowerCase();
    const target = event.target;
    const typing =
      target instanceof HTMLInputElement ||
      target instanceof HTMLSelectElement ||
      target instanceof HTMLTextAreaElement ||
      (target instanceof HTMLElement && target.isContentEditable);

    if (key === "escape") {
      keysDown.clear();
      if (!saveModal.hidden) {
        closeSaveModal();
      } else if (!modal.hidden) {
        closeNewGameModal();
      } else if (!mainMenu.hidden) {
        return;
      } else if (activeTool === "track" && trackStartNodeId !== null) {
        cancelTrackDrawing();
        showToast("已取消当前轨道起点");
      } else if (activeTool !== "inspect" && activeTool !== "pan") {
        setTool("inspect");
      }
      return;
    }

    if (typing) {
      return;
    }

    if (!mainMenu.hidden || !modal.hidden || !saveModal.hidden || !snapshot) {
      return;
    }

    if (["w", "a", "s", "d", "arrowup", "arrowdown", "arrowleft", "arrowright"].includes(key)) {
      keysDown.add(key);
      event.preventDefault();
      return;
    }

    if (event.repeat) {
      return;
    }
    if (key === " ") {
      event.preventDefault();
      togglePause();
    } else if (key === "1") {
      setSpeed(1);
    } else if (key === "2") {
      setSpeed(2);
    } else if (key === "3") {
      setSpeed(4);
    } else if (key === "4") {
      setSpeed(8);
    } else if (key === "b") {
      setTool("demolish");
    }
  });
}

async function initPixi(): Promise<void> {
  app = new Application();
  await app.init({
    background: "#c8c5b6",
    antialias: true,
    autoDensity: true,
    autoStart: false,
    resolution: Math.min(window.devicePixelRatio || 1, 2),
    resizeTo: window,
  });
  canvasHost.append(app.canvas);
  worldLayer = new Container();
  terrainLayer = new Container();
  overlayLayer = new Container();
  staticOverlayGraphics = new Graphics();
  dynamicOverlayGraphics = new Graphics();
  staticOverlayLabels = new Container();
  dynamicOverlayLabels = new Container();
  waitingCountLayer = new Container();
  overlayLayer.addChild(
    staticOverlayGraphics,
    dynamicOverlayGraphics,
    waitingCountLayer,
    staticOverlayLabels,
    dynamicOverlayLabels,
  );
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
  if (
    game &&
    snapshot &&
    mainMenu.hidden &&
    modal.hidden &&
    saveModal.hidden &&
    keysDown.size > 0
  ) {
    const panSpeed = (560 * delta) / 1000 / Math.max(0.8, Math.min(1.5, camera.zoom));
    let panX = 0;
    let panY = 0;
    if (keysDown.has("a") || keysDown.has("arrowleft")) panX += panSpeed;
    if (keysDown.has("d") || keysDown.has("arrowright")) panX -= panSpeed;
    if (keysDown.has("w") || keysDown.has("arrowup")) panY += panSpeed;
    if (keysDown.has("s") || keysDown.has("arrowdown")) panY -= panSpeed;
    if (panX !== 0 || panY !== 0) {
      camera.x += panX;
      camera.y += panY;
      applyCamera();
    }
  }
  if (game && snapshot) {
    let advanced = false;
    if (simulationSpeed > 0) {
      simulationCarry += delta * simulationSpeed;
      const wholeMilliseconds = Math.floor(simulationCarry);
      if (wholeMilliseconds > 0) {
        simulationCarry -= wholeMilliseconds;
        game.advance_ms(wholeMilliseconds);
        advanced = true;
      }
    }
    if (advanced) {
      const snapshotInterval =
        snapshot.stats.trains > 0 || snapshot.stats.activePassengers > 0
          ? SNAPSHOT_INTERVAL_ACTIVE_MS
          : SNAPSHOT_INTERVAL_IDLE_MS;
      if (now - lastSnapshotAt >= snapshotInterval) {
        lastSnapshotAt = now;
        refreshSnapshot();
      }
    }
    if (
      snapshot.settlement &&
      !savingPromise &&
      snapshot.revision !== lastSavedRevision &&
      now - lastAutosaveAt > AUTOSAVE_INTERVAL_MS
    ) {
      lastAutosaveAt = now;
      void saveCurrentToSlot(false, true);
    }
  }
  if (renderRequested) {
    renderRequested = false;
    app.render();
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
  statusMessage.textContent = `Rust 模拟内核 v${version} 已加载`;
  showMainMenu();
  if (import.meta.env.PROD && "serviceWorker" in navigator) {
    void navigator.serviceWorker.register("./sw.js").catch(() => {
      // PWA offline shell is optional; the game still runs normally without registration.
    });
  }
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
    lineCapacity: Math.max(1, Math.min(255, Math.round(Number(stationLineCapacityInput.value) || 1))),
  };
}

function updateStationQuoteCard(): void {
  if (!currentStationQuote) {
    stationQuoteCard.classList.remove("bad");
    stationQuoteCard.innerHTML = `<span>将鼠标移到地图上预览车站方案</span>`;
    return;
  }
  const quote = currentStationQuote;
  const upgrade = quote.mode === "upgrade";
  const bad = !quote.valid || !quote.affordable;
  stationQuoteCard.classList.toggle("bad", bad);
  const status =
    quote.reason ??
    (upgrade
      ? quote.totalCost > 0
        ? "点击“应用升级”立即完成"
        : "当前配置无需改动"
      : "点击地图立即建成");
  const templateLabel = rules.stationTemplates[quote.templateId]?.label ?? quote.templateId;
  stationQuoteCard.innerHTML = `
    <span>${escapeHtml(templateLabel)} · ${quote.lineCapacity} 条接入线 · ${quote.platformLengthCars} 节站台</span>
    <strong>${formatMoney(quote.totalCost, false)}</strong>
    <div class="quote-grid">
      <span>${upgrade ? "升级差额" : "土建费用"}</span><strong>${formatMoney(quote.engineeringCost, false)}</strong>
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
    trackAngleDrag = null;
    nodeHeadingBox.hidden = true;
    return;
  }
  if (nodeDegree(node.id) > 0) {
    nodeHeadingBox.hidden = true;
    return;
  }
  nodeHeadingBox.hidden = false;
  if (node.headingRad === null) {
    nodeHeadingLabel.textContent = "自动";
  } else {
    const degrees = Math.round(((node.headingRad * 180) / Math.PI) * 10) / 10;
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



function renderStationSelectionState(): void {
  const station =
    selectedStationId === null
      ? undefined
      : snapshot?.stations.find((candidate) => candidate.id === selectedStationId);
  stationSelection.hidden = !station;
  applyStationUpgradeButton.hidden = !station;
  if (station) {
    stationSelectionName.textContent = `正在升级：${station.name}`;
  }
}

function findNearestStation(point: TrackPoint, maxDistanceM = 380): Station | null {
  if (!snapshot) {
    return null;
  }
  let nearest: Station | null = null;
  let nearestDistance = maxDistanceM;
  for (const station of snapshot.stations) {
    const node = snapshot.trackNodes.find((candidate) => candidate.id === station.nodeId);
    if (!node) {
      continue;
    }
    const distance = Math.hypot(point.x - node.xM, point.y - node.yM);
    if (distance < nearestDistance) {
      nearestDistance = distance;
      nearest = station;
    }
  }
  return nearest;
}

function selectStationForUpgrade(stationId: number): void {
  const station = snapshot?.stations.find((candidate) => candidate.id === stationId);
  if (!station) {
    return;
  }
  selectedStationId = stationId;
  stationFormSelect.value = station.form;
  stationTemplateSelect.value = station.templateId;
  stationLineCapacityInput.value = String(station.lineCapacity);
  stationPlatformLengthSelect.value = String(station.platformLengthCars);
  renderStationSelectionState();
  requestStationQuote(true);
  redrawOverlay();
}

function clearStationSelection(): void {
  selectedStationId = null;
  currentStationQuote = null;
  renderStationSelectionState();
  updateStationQuoteCard();
  redrawOverlay();
}

function applyStationUpgrade(): void {
  if (!game || selectedStationId === null) {
    return;
  }
  try {
    game.upgrade_station_json(
      selectedStationId,
      JSON.stringify(currentStationInput()),
    );
    const stationId = selectedStationId;
    currentStationQuote = null;
    refreshSnapshot(true);
    selectStationForUpgrade(stationId);
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

function requestStationQuote(force = false): void {
  if (!game || activeTool !== "station") {
    return;
  }
  const station =
    selectedStationId === null
      ? undefined
      : snapshot?.stations.find((candidate) => candidate.id === selectedStationId);
  if (!station && !hoverWorld) {
    return;
  }
  const now = performance.now();
  if (!force && now - lastStationQuoteAt < 90) {
    return;
  }
  lastStationQuoteAt = now;
  try {
    currentStationQuote = station
      ? (JSON.parse(
          game.station_upgrade_quote_json(
            station.id,
            JSON.stringify(currentStationInput()),
          ),
        ) as StationQuote)
      : (JSON.parse(
          game.station_quote_json(
            hoverWorld!.x,
            hoverWorld!.y,
            JSON.stringify(currentStationInput()),
          ),
        ) as StationQuote);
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
    game.build_station_json(hoverWorld.x, hoverWorld.y, JSON.stringify(input));
    currentStationQuote = null;
    refreshSnapshot(true);
    renderInfoPanels();
    redrawOverlay();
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

function findDemolitionTarget(point: TrackPoint): DemolitionTarget | null {
  if (!snapshot) {
    return null;
  }
  for (const station of snapshot.stations) {
    const node = snapshot.trackNodes.find((candidate) => candidate.id === station.nodeId);
    if (node && Math.hypot(point.x - node.xM, point.y - node.yM) <= 360) {
      return { kind: "station", id: station.id, nodeId: node.id };
    }
  }
  for (const node of snapshot.trackNodes) {
    if (
      node.stationId === null &&
      Math.hypot(point.x - node.xM, point.y - node.yM) <= 260
    ) {
      return { kind: "node", id: node.id, nodeId: node.id };
    }
  }
  const edge = findNearestEdge(point, 220);
  return edge ? { kind: "edge", id: edge.id } : null;
}

function demolishAtCursor(): void {
  if (!game || !hoverWorld) {
    return;
  }
  const target = findDemolitionTarget(hoverWorld);
  if (!target) {
    showToast("这里没有可拆除的设施", "error");
    return;
  }
  try {
    if (target.kind === "station") {
      game.remove_station_json(target.id);
    } else if (target.kind === "node") {
      game.remove_track_node_json(target.id);
    } else {
      game.remove_track_edge_json(target.id);
    }
    if (selectedEdgeId === target.id) {
      selectedEdgeId = null;
    }
    currentTrackQuote = null;
    refreshSnapshot(true);
    renderEdgeControls();
    renderInfoPanels();
    redrawOverlay();
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

function deleteSelectedLine(): void {
  if (!game || selectedLineId === null) {
    return;
  }
  try {
    game.delete_line_json(selectedLineId);
    selectedLineId = null;
    refreshSnapshot(true);
    renderOperationsPanel();
    redrawOverlay();
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}
function normalizeAngle(angle: number): number {
  return Math.atan2(Math.sin(angle), Math.cos(angle));
}

function nodeDegree(nodeId: number): number {
  return (snapshot?.trackEdges ?? []).filter(
    (edge) => edge.fromNodeId === nodeId || edge.toNodeId === nodeId,
  ).length;
}

function outwardAngleForEdge(edge: TrackEdge, node: TrackNode): number | null {
  if (edge.fromNodeId === node.id) {
    const dx = edge.control1.x - node.xM;
    const dy = edge.control1.y - node.yM;
    return Math.hypot(dx, dy) > 1e-6 ? Math.atan2(dy, dx) : null;
  }
  if (edge.toNodeId === node.id) {
    const dx = edge.control2.x - node.xM;
    const dy = edge.control2.y - node.yM;
    return Math.hypot(dx, dy) > 1e-6 ? Math.atan2(dy, dx) : null;
  }
  return null;
}

function angleOffsetLabel(offsetDegrees: number): string {
  if (offsetDegrees === 0) {
    return "直行";
  }
  if (Math.abs(offsetDegrees) === 180) {
    return "反向";
  }
  if (Math.abs(offsetDegrees) === 90) {
    return `${offsetDegrees > 0 ? "+" : ""}${offsetDegrees}° T`;
  }
  return `${offsetDegrees > 0 ? "+" : ""}${offsetDegrees}°`;
}

function normalizeDegrees(degrees: number): number {
  return (normalizeAngle((degrees * Math.PI) / 180) * 180) / Math.PI;
}

function formatHeadingValue(degrees: number): string {
  const normalized = Math.round(normalizeDegrees(degrees) * 10) / 10;
  const value = Number.isInteger(normalized) ? String(normalized) : normalized.toFixed(1);
  return `${normalized > 0 ? "+" : ""}${value}°`;
}

function sourceAngleHandlePoint(node: TrackNode, headingDegrees: number): TrackPoint {
  const radians = (headingDegrees * Math.PI) / 180;
  return {
    x: node.xM + Math.cos(radians) * TRACK_ANGLE_HANDLE_RADIUS,
    y: node.yM + Math.sin(radians) * TRACK_ANGLE_HANDLE_RADIUS,
  };
}

function isOverSourceAngleHandle(point: TrackPoint): boolean {
  if (
    activeTool !== "track" ||
    trackStartNodeId === null ||
    selectedTrackHeadingDegrees === null
  ) {
    return false;
  }
  const node = snapshot?.trackNodes.find((candidate) => candidate.id === trackStartNodeId);
  if (!node) {
    return false;
  }
  const handle = sourceAngleHandlePoint(node, selectedTrackHeadingDegrees);
  return Math.hypot(point.x - handle.x, point.y - handle.y) <= 220;
}

function incidentAngles(node: TrackNode): number[] {
  if (!snapshot) {
    return [];
  }
  return snapshot.trackEdges
    .filter((edge) => edge.fromNodeId === node.id || edge.toNodeId === node.id)
    .map((edge) => outwardAngleForEdge(edge, node))
    .filter((angle): angle is number => angle !== null);
}

function buildSourceAngleOptions(node: TrackNode): TrackAngleOption[] {
  const occupied = incidentAngles(node);
  if (occupied.length === 0) {
    return [];
  }
  const base =
    occupied.length === 1
      ? normalizeAngle(occupied[0] + Math.PI)
      : node.headingRad ?? normalizeAngle(occupied[0] + Math.PI);
  return [0, 45, 90, 135, 180, -135, -90, -45].map((offsetDegrees) => {
    const heading = normalizeAngle(base + (offsetDegrees * Math.PI) / 180);
    return {
      headingDegrees: (heading * 180) / Math.PI,
      handleRadians: heading,
      offsetDegrees,
      label: angleOffsetLabel(offsetDegrees),
    };
  });
}

function buildTargetAngleOptions(node: TrackNode): TrackAngleOption[] {
  const occupied = incidentAngles(node);
  if (occupied.length === 0) {
    return [];
  }
  const axis = node.headingRad ?? normalizeAngle(occupied[0] + Math.PI);
  return [0, 45, 90, 135, 180, -135, -90, -45].map((offsetDegrees) => {
    const arrival = normalizeAngle(axis + (offsetDegrees * Math.PI) / 180);
    return {
      headingDegrees: (arrival * 180) / Math.PI,
      handleRadians: normalizeAngle(arrival + Math.PI),
      offsetDegrees,
      label: angleOffsetLabel(offsetDegrees),
    };
  });
}

function renderAnglePicker(
  container: HTMLDivElement,
  options: TrackAngleOption[],
  selectedDegrees: number | null,
  onPick: (option: TrackAngleOption) => void,
): string {
  container.replaceChildren();
  let selectedLabel = "直行";
  for (const option of options) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = option.label;
    const selected =
      selectedDegrees !== null &&
      Math.abs(
        normalizeAngle(((option.headingDegrees - selectedDegrees) * Math.PI) / 180),
      ) < 0.002;
    button.classList.toggle("active", selected);
    if (selected) {
      selectedLabel = option.label;
    }
    button.addEventListener("click", () => onPick(option));
    container.append(button);
  }
  return selectedLabel;
}

function updateTrackAngleUi(): void {
  trackAngleBox.hidden = trackAngleOptions.length === 0;
  trackTargetAngleBox.hidden = trackTargetAngleOptions.length === 0;

  const normalizedDegrees =
    selectedTrackHeadingDegrees === null
      ? 0
      : normalizeDegrees(selectedTrackHeadingDegrees);
  if (document.activeElement !== trackAngleSlider) {
    trackAngleSlider.value = normalizedDegrees.toFixed(1);
  }

  renderAnglePicker(
    trackAngleOptionsContainer,
    trackAngleOptions,
    selectedTrackHeadingDegrees,
    (option) => {
      selectedTrackHeadingDegrees = option.headingDegrees;
      updateTrackAngleUi();
      requestTrackQuote(true);
      redrawOverlay();
    },
  );
  const matchedOption = trackAngleOptions.find(
    (option) =>
      selectedTrackHeadingDegrees !== null &&
      Math.abs(
        normalizeAngle(
          ((option.headingDegrees - selectedTrackHeadingDegrees) * Math.PI) / 180,
        ),
      ) < 0.001,
  );
  trackAngleLabel.textContent =
    selectedTrackHeadingDegrees === null
      ? "沿原线直行"
      : matchedOption?.offsetDegrees === 0
        ? "沿原线直行"
        : matchedOption
          ? matchedOption.label
          : formatHeadingValue(selectedTrackHeadingDegrees);

  const targetLabel = renderAnglePicker(
    trackTargetAngleOptionsContainer,
    trackTargetAngleOptions,
    selectedTargetHeadingDegrees,
    (option) => {
      selectedTargetHeadingDegrees = option.headingDegrees;
      updateTrackAngleUi();
      requestTrackQuote(true);
      redrawOverlay();
    },
  );
  trackTargetAngleLabel.textContent =
    targetLabel === "直行" ? "沿原线直行" : `选择：${targetLabel}`;
}

function clearTrackTargetAngles(): void {
  trackTargetAngleOptions = [];
  trackTargetNodeId = null;
  selectedTargetHeadingDegrees = null;
  updateTrackAngleUi();
}

function prepareTrackAngleOptions(nodeId: number): void {
  const node = snapshot?.trackNodes.find((candidate) => candidate.id === nodeId);
  trackAngleOptions = node ? buildSourceAngleOptions(node) : [];
  const straight = trackAngleOptions.find((option) => option.offsetDegrees === 0);
  selectedTrackHeadingDegrees = straight?.headingDegrees ?? null;
  clearTrackTargetAngles();
  updateNodeHeadingControl();
}

function prepareTrackTargetAngles(node: TrackNode, chordHeading: number): void {
  if (nodeDegree(node.id) === 0) {
    if (trackTargetNodeId !== null) {
      clearTrackTargetAngles();
    }
    return;
  }
  if (trackTargetNodeId === node.id && trackTargetAngleOptions.length > 0) {
    return;
  }
  trackTargetNodeId = node.id;
  trackTargetAngleOptions = buildTargetAngleOptions(node);
  let best: TrackAngleOption | null = null;
  let bestDifference = Number.POSITIVE_INFINITY;
  for (const option of trackTargetAngleOptions) {
    const difference = Math.abs(
      normalizeAngle((option.headingDegrees * Math.PI) / 180 - chordHeading),
    );
    if (difference < bestDifference) {
      bestDifference = difference;
      best = option;
    }
  }
  selectedTargetHeadingDegrees = best?.headingDegrees ?? null;
  updateTrackAngleUi();
}

function angleHandlePoint(node: TrackNode, option: TrackAngleOption): TrackPoint {
  return {
    x: node.xM + Math.cos(option.handleRadians) * TRACK_ANGLE_HANDLE_RADIUS,
    y: node.yM + Math.sin(option.handleRadians) * TRACK_ANGLE_HANDLE_RADIUS,
  };
}
function drawAngleHandles(
  node: TrackNode,
  options: TrackAngleOption[],
  selectedDegrees: number | null,
  colour: number,
): void {
  for (const option of options) {
    const selected =
      selectedDegrees !== null &&
      Math.abs(
        normalizeAngle(((option.headingDegrees - selectedDegrees) * Math.PI) / 180),
      ) < 0.002;
    const handle = angleHandlePoint(node, option);
    dynamicOverlayGraphics
      .moveTo(node.xM, node.yM)
      .lineTo(handle.x, handle.y)
      .stroke({ color: colour, width: 18, alpha: 0.36 });
    dynamicOverlayGraphics
      .circle(handle.x, handle.y, selected ? 124 : 102)
      .fill({ color: selected ? colour : 0xf8f4e9, alpha: 0.98 })
      .stroke({ color: colour, width: 36, alpha: 0.96 });
    const label = new Text({
      text: option.label,
      style: {
        fontFamily: "Manrope, Microsoft YaHei, sans-serif",
        fontSize: 96,
        fontWeight: "700",
        fill: selected ? 0xffffff : 0x17252c,
        stroke: selected ? undefined : { color: 0xf8f4e9, width: 18 },
      },
    });
    label.anchor.set(0.5);
    label.position.set(handle.x, handle.y);
    dynamicOverlayLabels.addChild(label);
  }
}

function drawSourceAngleHandle(node: TrackNode, headingDegrees: number, colour: number): void {
  const handle = sourceAngleHandlePoint(node, headingDegrees);
  dynamicOverlayGraphics
    .moveTo(node.xM, node.yM)
    .lineTo(handle.x, handle.y)
    .stroke({ color: colour, width: 24, alpha: 0.64 });
  dynamicOverlayGraphics
    .circle(handle.x, handle.y, 136)
    .fill({ color: colour, alpha: 0.98 })
    .stroke({ color: 0xf8f4e9, width: 30, alpha: 0.96 });
  const label = new Text({
    text: formatHeadingValue(headingDegrees),
    style: {
      fontFamily: "Manrope, Microsoft YaHei, sans-serif",
      fontSize: 86,
      fontWeight: "800",
      fill: 0xffffff,
    },
  });
  label.anchor.set(0.5);
  label.position.set(handle.x, handle.y);
  dynamicOverlayLabels.addChild(label);
}

function startSourceAngleDrag(point: TrackPoint, event: PointerEvent): boolean {
  if (!isOverSourceAngleHandle(point) || trackStartNodeId === null) {
    return false;
  }
  trackAngleDrag = { pointerId: event.pointerId, nodeId: trackStartNodeId };
  app.canvas.setPointerCapture(event.pointerId);
  app.canvas.style.cursor = "grabbing";
  updateSourceAngleDrag(point);
  return true;
}

function updateSourceAngleDrag(point: TrackPoint): void {
  if (!trackAngleDrag) {
    return;
  }
  const node = snapshot?.trackNodes.find((candidate) => candidate.id === trackAngleDrag?.nodeId);
  if (!node) {
    return;
  }
  selectedTrackHeadingDegrees = normalizeDegrees(
    (Math.atan2(point.y - node.yM, point.x - node.xM) * 180) / Math.PI,
  );
  updateTrackAngleUi();
  requestTrackQuote(true);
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
  const fromNode = snapshot?.trackNodes.find((node) => node.id === trackStartNodeId);
  if (canSnap && targetNode && fromNode) {
    const chordHeading = Math.atan2(
      targetNode.yM - fromNode.yM,
      targetNode.xM - fromNode.xM,
    );
    prepareTrackTargetAngles(targetNode, chordHeading);
  }
  try {
    currentTrackQuote = JSON.parse(
      game.track_quote_json(
        trackStartNodeId,
        targetX,
        targetY,
        targetNodeId,
        trackMode,
        selectedTrackHeadingDegrees ?? Number.NaN,
        canSnap ? selectedTargetHeadingDegrees ?? Number.NaN : Number.NaN,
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
  trackAngleDrag = null;
  trackAngleOptions = [];
  selectedTrackHeadingDegrees = null;
  trackTargetAngleOptions = [];
  trackTargetNodeId = null;
  selectedTargetHeadingDegrees = null;
  currentTrackQuote = null;
  updateTrackAngleUi();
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
      prepareTrackAngleOptions(trackStartNodeId);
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
        selectedTrackHeadingDegrees ?? Number.NaN,
        targetNodeId !== 0 ? selectedTargetHeadingDegrees ?? Number.NaN : Number.NaN,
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
    prepareTrackAngleOptions(trackStartNodeId);
    updateTrackQuoteCard();
    redrawOverlay();
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}




function lineWaypointLabel(waypoint: LineWaypoint): string {
  if (waypoint.stationId !== null) {
    const station = snapshot?.stations.find((candidate) => candidate.id === waypoint.stationId);
    return station ? `车站：${station.name}` : `车站 #${waypoint.stationId}`;
  }
  return `经由节点 #${waypoint.nodeId}`;
}

function platformLabel(station: Station, track: number): string {
  const group = station.platformGroups.find((candidate) => candidate.tracks.includes(track));
  if (!group) {
    return `股道 ${track + 1}`;
  }
  const kind = group.kind === "island" ? "岛式月台" : "侧式月台";
  const level = group.level > 0 ? ` · L${group.level + 1}` : "";
  return `${kind} ${group.id + 1} · 股道 ${track + 1}${level}`;
}

function renderOperationsPanel(): void {
  if (!snapshot) {
    return;
  }
  if (selectedLineId !== null && !snapshot.lines.some((line) => line.id === selectedLineId)) {
    selectedLineId = null;
  }
  lineList.replaceChildren();
  for (const line of snapshot.lines) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = `line-item${line.id === selectedLineId ? " active" : ""}`;
    const status = line.valid
      ? line.trainCount > 0
        ? `${line.trainCount} 列 · 间隔 ${line.headwayS.toFixed(0)}s`
        : "待配置列车"
      : "编辑中";
    button.innerHTML = `
      <span class="line-swatch" style="background:${escapeHtml(line.color)}"></span>
      <span>
        <strong>${escapeHtml(line.name)}</strong>
        <small>${line.stopStationIds.length} 站 · ${line.waypoints.length} 路径点</small>
      </span>
      <span class="line-item-status${line.error ? " error" : ""}">${escapeHtml(status)}</span>
    `;
    button.addEventListener("click", () => {
      selectedLineId = line.id;
      renderOperationsPanel();
      redrawOverlay();
    });
    lineList.append(button);
  }
  if (snapshot.lines.length === 0) {
    lineList.innerHTML = `<p class="muted">还没有线路。点击“新建线路”，再在地图上添加路径点。</p>`;
  }

  const line = snapshot.lines.find((candidate) => candidate.id === selectedLineId);
  lineEditor.hidden = !line;
  if (!line) {
    return;
  }
  lineColorDot.style.background = line.color;
  lineEditorName.textContent = `${line.name} · #${line.id}`;
  lineLoopCheckbox.checked = line.closedLoop;
  if (line.trainComposition) {
    lineCompositionSelect.value = `${line.trainComposition.cars}${line.trainComposition.trainType.toUpperCase()}`;
  }
  if (line.trainCount > 0) {
    lineTrainCountInput.value = String(line.trainCount);
  }
  lineWaypointList.replaceChildren();
  for (const waypoint of line.waypoints) {
    const item = document.createElement("li");
    item.textContent = lineWaypointLabel(waypoint);
    lineWaypointList.append(item);
  }
  if (line.waypoints.length === 0) {
    lineWaypointList.innerHTML = `<li>点击地图上的车站或自由节点开始布线</li>`;
  }

  const bad = !line.valid && line.waypoints.length >= 2;
  lineServiceQuote.classList.toggle("bad", bad);
  if (line.waypoints.length < 2) {
    lineServiceQuote.innerHTML = `<span>添加至少两个路径点后可配置列车</span>`;
  } else if (line.error) {
    lineServiceQuote.innerHTML = `<span>线路</span><strong>不可运行</strong><span>${escapeHtml(line.error)}</span>`;
  } else if (line.trainCount > 0 && line.trainComposition) {
    lineServiceQuote.innerHTML = `
      <span>${line.trainComposition.cars}${line.trainComposition.trainType.toUpperCase()} × ${line.trainCount} 列</span>
      <strong>间隔约 ${line.headwayS.toFixed(0)}s</strong>
      <span>线路长度 ${(line.routeLengthM / 1000).toFixed(2)} km · ${line.stopStationIds.length} 个停靠站</span>
    `;
  } else {
    lineServiceQuote.innerHTML = `<span>线路已成形，可配置列车。</span>`;
  }

  platformAssignmentList.replaceChildren();
  for (const stationId of line.stopStationIds) {
    const station = snapshot.stations.find((candidate) => candidate.id === stationId);
    if (!station) {
      continue;
    }
    const row = document.createElement("label");
    row.className = "platform-row";
    const name = document.createElement("span");
    name.textContent = station.name;
    const select = document.createElement("select");
    const currentTrack =
      station.assignedLines.find((assignment) => assignment.lineId === line.id)?.track ?? 0;
    for (let track = 0; track < station.totalTracks; track += 1) {
      const option = document.createElement("option");
      option.value = String(track);
      option.textContent = platformLabel(station, track);
      select.append(option);
    }
    select.value = String(currentTrack);
    select.addEventListener("change", () => {
      try {
        game?.set_line_platform(line.id, station.id, Number(select.value));
        refreshSnapshot(true);
        renderOperationsPanel();
        redrawOverlay();
      } catch (error) {
        showToast(errorMessage(error), "error");
      }
    });
    row.append(name, select);
    platformAssignmentList.append(row);
  }
}

function ensureLineForEditing(): void {
  if (!game || !snapshot?.settlement) {
    return;
  }
  if (snapshot.lines.length === 0) {
    selectedLineId = game.create_line("", "");
    refreshSnapshot(true);
    return;
  }
  if (selectedLineId === null || !snapshot.lines.some((line) => line.id === selectedLineId)) {
    selectedLineId = snapshot.lines[0].id;
  }
}
function createNewLine(): void {
  if (!game || !snapshot?.settlement) {
    showToast("请先建立初始聚落，再创建线路", "error");
    return;
  }
  const lineId = game.create_line("", "");
  selectedLineId = lineId;
  refreshSnapshot(true);
  renderOperationsPanel();
  redrawOverlay();
}

function addLineWaypointAtCursor(): void {
  if (!game || !snapshot || !hoverWorld) {
    return;
  }
  if (selectedLineId === null) {
    showToast("请先在右侧新建或选择一条线路", "error");
    return;
  }
  const node = nearestTrackNode(hoverWorld, 380);
  if (!node) {
    showToast("请点击已有车站或自由轨道节点作为路径点", "error");
    return;
  }
  try {
    const outcome = JSON.parse(
      game.add_line_waypoint_json(selectedLineId, node.id),
    ) as { valid: boolean; error: string | null; waypointCount: number };
    refreshSnapshot(true);
    renderOperationsPanel();
    redrawOverlay();
    if (!outcome.valid && outcome.error) {
      showToast(outcome.error, "error");
    }
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

function applyLineService(): void {
  if (!game || !snapshot || selectedLineId === null) {
    return;
  }
  const requested = Math.round(Number(lineTrainCountInput.value) || 0);
  const count = Math.max(0, Math.min(0xffff_ffff, Number.isFinite(requested) ? requested : 0));
  lineTrainCountInput.value = String(count);
  try {
    game.set_line_service_json(selectedLineId, lineCompositionSelect.value, count);
    refreshSnapshot(true);
    renderOperationsPanel();
    redrawOverlay();
  } catch (error) {
    showToast(errorMessage(error), "error");
  }
}

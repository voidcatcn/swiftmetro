use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::city::{BlockedArea, Building, CityGrowthReport, CityState, CitySummary, GrowthAnchor};
use crate::config::{ConfigError, GameConfig, GoalPreset, MapPreset};
use crate::infrastructure::{
    sample_control_curve, station_cost, EdgeDirection, InfrastructureState, Point, Station,
    StationEngineeringPlan, StationForm, StationPlanRequest, StructureMode, TrackEdge, TrackNode,
    TrackPlanRequest,
};
use crate::operations::{
    passengers_for_snapshot, step_operations, LineMutationOutcome, OperationError, OperationsState,
    PassengerSnapshot, ServicePlan, TrainComposition, TransitLine,
};
use crate::world::{estimate_settlement_population, World};

pub const FIXED_STEP_MS: u64 = 250;
pub const GAME_DAY_MS: u64 = 24_000;
pub const GAME_MONTH_DAYS: u64 = 30;
const STATION_MAINTENANCE_PER_MONTH: f64 = 30_000.0;
const TRACK_MAINTENANCE_PER_KM_MONTH: f64 = 45_000.0;
const TRAIN_MAINTENANCE_PER_CAR_MONTH: f64 = 9_000.0;

#[derive(Debug, Error)]
pub enum GameError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("未知地图预设：{0}")]
    UnknownMap(String),
    #[error("未知资金模式：{0}")]
    UnknownBudgetMode(String),
    #[error("未知目标预设：{0}")]
    UnknownGoal(String),
    #[error("探测中心超出地图范围")]
    OutOfBounds,
    #[error("探测半径无效")]
    InvalidRadius,
    #[error("该区域已经完成探测，无需重复付费")]
    NoNewSurveyData,
    #[error("资金不足：需要 {required:.0}，当前只有 {available:.0}")]
    InsufficientFunds { required: f64, available: f64 },
    #[error("所选初始聚落不存在")]
    InvalidSite,
    #[error("本地图已经建立初始聚落")]
    SettlementAlreadyExists,
    #[error("未知结构形式：{0}")]
    InvalidMode(String),
    #[error("轨道节点不存在：{0}")]
    UnknownNode(u32),
    #[error("当前节点已接入轨道，请使用可视化连接角度")]
    NodeHeadingLocked,
    #[error("方向角无效")]
    InvalidHeading,
    #[error("工程不可施工：{0}")]
    InvalidConstruction(String),
    #[error(transparent)]
    Operation(#[from] OperationError),
    #[error("未知轨道方向：{0}")]
    UnknownEdgeDirection(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BudgetMode {
    Budget,
    Unlimited,
}

impl BudgetMode {
    pub fn parse(value: &str) -> Result<Self, GameError> {
        match value {
            "budget" => Ok(Self::Budget),
            "unlimited" => Ok(Self::Unlimited),
            _ => Err(GameError::UnknownBudgetMode(value.to_owned())),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Budget => "budget",
            Self::Unlimited => "unlimited",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementState {
    pub site_id: u32,
    pub label: String,
    pub x_m: f64,
    pub y_m: f64,
    pub founded_day: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStats {
    pub population: u32,
    pub jobs: u32,
    pub buildings: u32,
    pub completed_trips: u64,
    pub average_wait_seconds: f64,
    pub hospital_coverage: f64,
    pub active_passengers: u32,
    pub stations: u32,
    pub lines: u32,
    pub trains: u32,
    pub track_edges: u32,
    pub track_nodes: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyQuote {
    pub x_m: f64,
    pub y_m: f64,
    pub radius_m: f64,
    pub cost: f64,
    pub new_cells: u32,
    pub affordable: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyOutcome {
    pub cost: f64,
    pub revealed_cells: u32,
    pub surveyed_cells: usize,
    pub total_cells: usize,
    pub coverage: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StationQuote {
    pub mode: String,
    pub station_id: Option<u32>,
    pub name: String,
    pub x_m: f64,
    pub y_m: f64,
    pub form: StationForm,
    pub template_id: String,
    pub platform_length_cars: u8,
    pub line_capacity: u8,
    pub valid: bool,
    pub reason: Option<String>,
    pub engineering_cost: f64,
    pub demolition_cost: f64,
    pub demolition_count: u32,
    pub displaced_residents: u32,
    pub displaced_jobs: u32,
    pub total_cost: f64,
    pub affordable: bool,
    pub footprint_radius_m: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StationOutcome {
    pub station_id: u32,
    pub node_id: u32,
    pub total_cost: f64,
    pub demolition_count: u32,
    pub displaced_residents: u32,
    pub displaced_jobs: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackQuote {
    pub from_node_id: u32,
    pub target_node_id: Option<u32>,
    pub target_x_m: f64,
    pub target_y_m: f64,
    pub requested_mode: StructureMode,
    pub resolved_mode: Option<StructureMode>,
    pub valid: bool,
    pub reason: Option<String>,
    pub from: Point,
    pub to: Point,
    pub control1: Point,
    pub control2: Point,
    pub start_heading_rad: f64,
    pub end_heading_rad: f64,
    pub length_m: f64,
    pub engineering_cost: f64,
    pub demolition_cost: f64,
    pub demolition_count: u32,
    pub total_cost: f64,
    pub affordable: bool,
    pub pier_count: u32,
    pub allowed_modes: Vec<StructureMode>,
    pub tunnel_layer: Option<u8>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackOutcome {
    pub edge_id: u32,
    pub from_node_id: u32,
    pub to_node_id: u32,
    pub resolved_mode: StructureMode,
    pub length_m: f64,
    pub total_cost: f64,
    pub demolition_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DemolitionOutcome {
    pub target_kind: String,
    pub target_id: u32,
    pub removed_edges: Vec<u32>,
    pub refund: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveProgress {
    #[serde(rename = "type")]
    pub kind: String,
    pub target: f64,
    pub comparison: String,
    pub current: f64,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalSnapshot {
    pub key: String,
    pub label: String,
    pub objectives: Vec<ObjectiveProgress>,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateSnapshot {
    pub id: u32,
    pub x_m: f64,
    pub y_m: f64,
    pub score: f32,
    pub estimated_population: u32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyFinanceSnapshot {
    pub fare_revenue: f64,
    pub subsidy: f64,
    pub maintenance: f64,
    pub net: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveySummary {
    pub surveyed_cells: usize,
    pub total_cells: usize,
    pub coverage: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainSnapshot {
    pub line_id: u32,
    pub x_m: f64,
    pub y_m: f64,
    pub blocked: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicGameSnapshot {
    pub static_signature: String,
    pub money: f64,
    pub goal: GoalSnapshot,
    pub time_ms: u64,
    pub game_hour: u32,
    pub game_day: u64,
    pub game_month: u64,
    pub survey: SurveySummary,
    pub finance: MonthlyFinanceSnapshot,
    pub stats: GameStats,
    pub trains: Vec<TrainSnapshot>,
    pub passengers: Vec<PassengerSnapshot>,
    pub revision: u64,
    pub last_event: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSnapshot {
    pub version: u32,
    pub static_signature: String,
    pub seed: u64,
    pub map_key: String,
    pub map_label: String,
    pub width_meters: f64,
    pub grid_size: u32,
    pub cell_meters: f64,
    pub budget_mode: BudgetMode,
    pub funds_unlimited: bool,
    pub money: f64,
    pub goal: GoalSnapshot,
    pub time_ms: u64,
    pub game_hour: u32,
    pub game_day: u64,
    pub game_month: u64,
    pub settlement: Option<SettlementState>,
    pub candidates: Vec<CandidateSnapshot>,
    pub survey: SurveySummary,
    pub finance: MonthlyFinanceSnapshot,
    pub stats: GameStats,
    pub buildings: Vec<Building>,
    pub stations: Vec<Station>,
    pub track_nodes: Vec<TrackNode>,
    pub track_edges: Vec<TrackEdge>,
    pub lines: Vec<TransitLine>,
    pub trains: Vec<TrainSnapshot>,
    pub passengers: Vec<PassengerSnapshot>,
    pub revision: u64,
    pub last_event: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub config: GameConfig,
    pub seed: u64,
    pub map_key: String,
    pub map_preset: MapPreset,
    pub world: World,
    pub city: CityState,
    pub infrastructure: InfrastructureState,
    pub operations: OperationsState,
    pub budget_mode: BudgetMode,
    pub goal_key: String,
    pub money: f64,
    pub elapsed_ms: u64,
    pub accumulator_ms: u64,
    pub settlement: Option<SettlementState>,
    pub stats: GameStats,
    pub last_finance_month: u64,
    #[serde(skip)]
    pub month_fare_revenue: f64,
    #[serde(skip)]
    pub month_completed_trips: u64,
    pub revision: u64,
    pub last_event: Option<String>,
}

impl GameState {
    pub fn new(
        seed: u64,
        map_key: &str,
        budget_mode: &str,
        goal_key: &str,
    ) -> Result<Self, GameError> {
        let config = GameConfig::load_embedded()?;
        Self::with_config(config, seed, map_key, budget_mode, goal_key)
    }

    pub fn with_config(
        config: GameConfig,
        seed: u64,
        map_key: &str,
        budget_mode: &str,
        goal_key: &str,
    ) -> Result<Self, GameError> {
        let preset = config
            .map_presets
            .get(map_key)
            .cloned()
            .ok_or_else(|| GameError::UnknownMap(map_key.to_owned()))?;
        let budget_mode = BudgetMode::parse(budget_mode)?;
        if !config.goals.contains_key(goal_key) {
            return Err(GameError::UnknownGoal(goal_key.to_owned()));
        }
        let starting_budget = config.economy.starting_budget;
        let world = World::generate(seed, map_key, &preset, &config);
        Ok(Self {
            config,
            seed,
            map_key: map_key.to_owned(),
            map_preset: preset,
            world,
            city: CityState::empty(),
            infrastructure: InfrastructureState::default(),
            operations: OperationsState::default(),
            budget_mode,
            goal_key: goal_key.to_owned(),
            money: starting_budget,
            elapsed_ms: 0,
            accumulator_ms: 0,
            settlement: None,
            stats: GameStats::default(),
            last_finance_month: 0,
            month_fare_revenue: 0.0,
            month_completed_trips: 0,
            revision: 1,
            last_event: Some("地图生成完成，请选择初始聚落".to_owned()),
        })
    }

    fn static_snapshot_signature(&self) -> String {
        let mut hasher = DefaultHasher::new();
        self.seed.hash(&mut hasher);
        self.map_key.hash(&mut hasher);
        if let Some(settlement) = &self.settlement {
            settlement.site_id.hash(&mut hasher);
            settlement.x_m.to_bits().hash(&mut hasher);
            settlement.y_m.to_bits().hash(&mut hasher);
            settlement.label.hash(&mut hasher);
        }
        self.city.buildings.len().hash(&mut hasher);
        for building in &self.city.buildings {
            building.id.hash(&mut hasher);
            building_kind_code(building.kind).hash(&mut hasher);
            building.level.hash(&mut hasher);
            building.residents.hash(&mut hasher);
            building.jobs.hash(&mut hasher);
        }
        self.infrastructure.nodes.len().hash(&mut hasher);
        for node in &self.infrastructure.nodes {
            node.id.hash(&mut hasher);
            node.x_m.to_bits().hash(&mut hasher);
            node.y_m.to_bits().hash(&mut hasher);
            node.station_id.hash(&mut hasher);
        }
        self.infrastructure.edges.len().hash(&mut hasher);
        for edge in &self.infrastructure.edges {
            edge.id.hash(&mut hasher);
            edge.from_node_id.hash(&mut hasher);
            edge.to_node_id.hash(&mut hasher);
            structure_mode_code(edge.resolved_mode).hash(&mut hasher);
            edge.control1.x.to_bits().hash(&mut hasher);
            edge.control1.y.to_bits().hash(&mut hasher);
            edge.control2.x.to_bits().hash(&mut hasher);
            edge.control2.y.to_bits().hash(&mut hasher);
            edge.piers.len().hash(&mut hasher);
            for pier in &edge.piers {
                pier.x.to_bits().hash(&mut hasher);
                pier.y.to_bits().hash(&mut hasher);
            }
        }
        self.infrastructure.stations.len().hash(&mut hasher);
        for station in &self.infrastructure.stations {
            station.id.hash(&mut hasher);
            station.node_id.hash(&mut hasher);
            station.name.hash(&mut hasher);
            station_form_code(station.form).hash(&mut hasher);
            station.template_id.hash(&mut hasher);
            station.platform_length_cars.hash(&mut hasher);
            station.line_capacity.hash(&mut hasher);
            station.total_tracks.hash(&mut hasher);
            station.terminal.hash(&mut hasher);
            for group in &station.platform_groups {
                group.id.hash(&mut hasher);
                group.kind.hash(&mut hasher);
                group.level.hash(&mut hasher);
                group.tracks.hash(&mut hasher);
            }
            for assignment in &station.assigned_lines {
                assignment.line_id.hash(&mut hasher);
                assignment.track.hash(&mut hasher);
            }
        }
        self.operations.lines.len().hash(&mut hasher);
        for line in &self.operations.lines {
            line.id.hash(&mut hasher);
            line.name.hash(&mut hasher);
            line.color.hash(&mut hasher);
            line.valid.hash(&mut hasher);
            line.closed_loop.hash(&mut hasher);
            line.train_count.hash(&mut hasher);
            line.headway_s.to_bits().hash(&mut hasher);
            line.error.hash(&mut hasher);
            if let Some(composition) = line.train_composition {
                composition.cars.hash(&mut hasher);
                match composition.train_type {
                    crate::operations::TrainType::A => 0_u8,
                    crate::operations::TrainType::B => 1_u8,
                }
                .hash(&mut hasher);
            }
            for waypoint in &line.waypoints {
                waypoint.node_id.hash(&mut hasher);
                waypoint.station_id.hash(&mut hasher);
            }
            line.route_nodes.hash(&mut hasher);
            line.route_edges.hash(&mut hasher);
            line.stop_station_ids.hash(&mut hasher);
            line.stop_route_indices.hash(&mut hasher);
        }
        self.world.candidates.len().hash(&mut hasher);
        for candidate in &self.world.candidates {
            candidate.id.hash(&mut hasher);
            candidate.x_m.to_bits().hash(&mut hasher);
            candidate.y_m.to_bits().hash(&mut hasher);
            candidate.score.to_bits().hash(&mut hasher);
            candidate.label.hash(&mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }

    pub fn dynamic_snapshot(&self) -> DynamicGameSnapshot {
        let goal = self.goal_snapshot();
        let surveyed_cells = self.world.surveyed_cells();
        let total_cells = self.world.len();
        let elapsed_minutes = self.elapsed_ms / 1_000;
        let game_hour = (elapsed_minutes % 24) as u32;
        let game_day = elapsed_minutes / 24;
        let monthly_maintenance = self.monthly_maintenance();
        let monthly_subsidy = self.config.economy.monthly_subsidy;
        let monthly_net = self.month_fare_revenue + monthly_subsidy - monthly_maintenance;
        DynamicGameSnapshot {
            static_signature: self.static_snapshot_signature(),
            money: self.money,
            goal,
            time_ms: self.elapsed_ms,
            game_hour,
            game_day,
            game_month: game_day / GAME_MONTH_DAYS,
            survey: SurveySummary {
                surveyed_cells,
                total_cells,
                coverage: surveyed_cells as f64 / total_cells.max(1) as f64,
            },
            finance: MonthlyFinanceSnapshot {
                fare_revenue: self.month_fare_revenue,
                subsidy: monthly_subsidy,
                maintenance: monthly_maintenance,
                net: monthly_net,
            },
            stats: self.stats.clone(),
            trains: self
                .operations
                .trains
                .iter()
                .map(|train| TrainSnapshot {
                    line_id: train.line_id,
                    x_m: train.x_m,
                    y_m: train.y_m,
                    blocked: train.blocked,
                })
                .collect(),
            passengers: passengers_for_snapshot(&self.operations),
            revision: self.revision,
            last_event: self.last_event.clone(),
        }
    }

    pub fn snapshot(&self) -> GameSnapshot {
        let dynamic = self.dynamic_snapshot();
        GameSnapshot {
            version: 4,
            static_signature: dynamic.static_signature,
            seed: self.seed,
            map_key: self.map_key.clone(),
            map_label: self.map_preset.label.clone(),
            width_meters: self.map_preset.width_meters,
            grid_size: self.map_preset.grid_size,
            cell_meters: self.map_preset.cell_meters,
            budget_mode: self.budget_mode,
            funds_unlimited: self.budget_mode == BudgetMode::Unlimited,
            money: dynamic.money,
            goal: dynamic.goal,
            time_ms: dynamic.time_ms,
            game_hour: dynamic.game_hour,
            game_day: dynamic.game_day,
            game_month: dynamic.game_month,
            settlement: self.settlement.clone(),
            candidates: self
                .world
                .candidates
                .iter()
                .map(|candidate| CandidateSnapshot {
                    id: candidate.id,
                    x_m: candidate.x_m,
                    y_m: candidate.y_m,
                    score: candidate.score,
                    estimated_population: estimate_settlement_population(candidate.score),
                    label: candidate.label.clone(),
                })
                .collect(),
            survey: dynamic.survey,
            finance: dynamic.finance,
            stats: dynamic.stats,
            buildings: self.city.buildings.clone(),
            stations: self.infrastructure.stations.clone(),
            track_nodes: self.infrastructure.nodes.clone(),
            track_edges: self.infrastructure.edges.clone(),
            lines: self.operations.lines.clone(),
            trains: dynamic.trains,
            passengers: dynamic.passengers,
            revision: dynamic.revision,
            last_event: dynamic.last_event,
        }
    }

    pub fn snapshot_json(&self) -> String {
        serde_json::to_string(&self.snapshot()).expect("快照必须可序列化")
    }

    pub fn dynamic_snapshot_json(&self) -> String {
        serde_json::to_string(&self.dynamic_snapshot()).expect("动态快照必须可序列化")
    }

    pub fn settle(&mut self, site_id: u32) -> Result<String, GameError> {
        if let Some(existing) = &self.settlement {
            if existing.site_id == site_id {
                return Ok(existing.label.clone());
            }
            return Err(GameError::SettlementAlreadyExists);
        }
        if !self
            .world
            .candidates
            .iter()
            .any(|candidate| candidate.id == site_id)
        {
            return Err(GameError::InvalidSite);
        }
        let candidate = self
            .world
            .settle(site_id)
            .map_err(|_| GameError::InvalidSite)?
            .clone();
        let day = self.elapsed_ms / GAME_DAY_MS;
        self.city = CityState::initialize(
            &self.world,
            candidate.x_m,
            candidate.y_m,
            estimate_settlement_population(candidate.score),
            self.seed,
            day,
        );
        self.settlement = Some(SettlementState {
            site_id,
            label: candidate.label.clone(),
            x_m: candidate.x_m,
            y_m: candidate.y_m,
            founded_day: day,
        });
        self.sync_stats();
        self.last_event = Some(format!(
            "{} 初始聚落建立完成，共 {} 座建筑",
            candidate.label,
            self.city.buildings.len()
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(candidate.label)
    }

    pub fn survey_quote(
        &self,
        x_m: f64,
        y_m: f64,
        radius_m: f64,
    ) -> Result<SurveyQuote, GameError> {
        if !(0.0..=self.world.width_m).contains(&x_m) || !(0.0..=self.world.width_m).contains(&y_m)
        {
            return Err(GameError::OutOfBounds);
        }
        if !radius_m.is_finite() || radius_m <= 0.0 {
            return Err(GameError::InvalidRadius);
        }
        let radius_m = radius_m.clamp(
            self.config.survey.min_radius_meters,
            self.config.survey.max_radius_meters,
        );
        let (cost, new_cells) = self
            .world
            .survey_quote(x_m, y_m, radius_m, &self.config)
            .map_err(|_| GameError::InvalidRadius)?;
        let affordable = self.can_afford(cost);
        let reason = if new_cells == 0 {
            Some("该区域已经探明".to_owned())
        } else if !affordable {
            Some("资金不足".to_owned())
        } else {
            None
        };
        Ok(SurveyQuote {
            x_m,
            y_m,
            radius_m,
            cost,
            new_cells,
            affordable,
            reason,
        })
    }

    pub fn survey_circle(
        &mut self,
        x_m: f64,
        y_m: f64,
        radius_m: f64,
    ) -> Result<SurveyOutcome, GameError> {
        let quote = self.survey_quote(x_m, y_m, radius_m)?;
        if quote.new_cells == 0 {
            return Err(GameError::NoNewSurveyData);
        }
        self.spend(quote.cost)?;
        let revealed = self
            .world
            .survey_circle(x_m, y_m, quote.radius_m)
            .map_err(|_| GameError::OutOfBounds)?;
        let surveyed_cells = self.world.surveyed_cells();
        let total_cells = self.world.len();
        self.last_event = Some(format!(
            "探测完成：新揭示 {revealed} 格，花费 ¥{:.0}K",
            quote.cost / 1_000.0
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(SurveyOutcome {
            cost: quote.cost,
            revealed_cells: revealed,
            surveyed_cells,
            total_cells,
            coverage: surveyed_cells as f64 / total_cells.max(1) as f64,
        })
    }

    pub fn preview_station(&self, request: &StationPlanRequest) -> Result<StationQuote, GameError> {
        let plan = self
            .infrastructure
            .plan_station(&self.world, &self.config, request);
        let demolition = if plan.valid {
            self.city.demolition_quote(
                &self.world,
                std::slice::from_ref(&plan.footprint),
                self.config.construction.demolition_compensation_multiplier,
            )
        } else {
            Default::default()
        };
        let total_cost = plan.engineering_cost + demolition.cost;
        let affordable = self.can_afford(total_cost);
        let reason = plan.reason.or_else(|| {
            if !affordable {
                Some("资金不足".to_owned())
            } else {
                None
            }
        });
        Ok(StationQuote {
            mode: "build".to_owned(),
            station_id: None,
            name: plan.name,
            x_m: plan.x_m,
            y_m: plan.y_m,
            form: plan.form,
            template_id: plan.template_id,
            platform_length_cars: plan.platform_length_cars,
            line_capacity: plan.line_capacity,
            valid: plan.valid,
            reason,
            engineering_cost: plan.engineering_cost,
            demolition_cost: demolition.cost,
            demolition_count: demolition.building_ids.len() as u32,
            displaced_residents: demolition.residents,
            displaced_jobs: demolition.jobs,
            total_cost,
            affordable,
            footprint_radius_m: plan.footprint.radius_m,
        })
    }

    pub fn build_station(
        &mut self,
        request: &StationPlanRequest,
    ) -> Result<StationOutcome, GameError> {
        let plan = self
            .infrastructure
            .plan_station(&self.world, &self.config, request);
        if !plan.valid {
            return Err(GameError::InvalidConstruction(
                plan.reason.unwrap_or_else(|| "车站方案无效".to_owned()),
            ));
        }
        let demolition = self.city.demolition_quote(
            &self.world,
            std::slice::from_ref(&plan.footprint),
            self.config.construction.demolition_compensation_multiplier,
        );
        let total_cost = plan.engineering_cost + demolition.cost;
        if !self.can_afford(total_cost) {
            return Err(GameError::InsufficientFunds {
                required: total_cost,
                available: self.money,
            });
        }
        self.apply_demolition(&demolition);
        self.spend(total_cost)?;
        let day = self.elapsed_ms / GAME_DAY_MS;
        let (station_id, node_id) = self.infrastructure.create_station(&plan, day);
        self.sync_stats();
        self.last_event = Some(format!(
            "车站“{}”建成：{} 股道，可接入 {} 条线路，站台 {} 节",
            plan.name, plan.total_tracks, plan.line_capacity, plan.platform_length_cars
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(StationOutcome {
            station_id,
            node_id,
            total_cost,
            demolition_count: demolition.building_ids.len() as u32,
            displaced_residents: demolition.residents,
            displaced_jobs: demolition.jobs,
        })
    }

    pub fn preview_station_upgrade(
        &self,
        station_id: u32,
        request: &StationPlanRequest,
    ) -> Result<StationQuote, GameError> {
        let (_, quote, _) = self.plan_station_upgrade(station_id, request)?;
        Ok(quote)
    }

    pub fn upgrade_station(
        &mut self,
        station_id: u32,
        request: &StationPlanRequest,
    ) -> Result<StationOutcome, GameError> {
        let (plan, quote, demolition) = self.plan_station_upgrade(station_id, request)?;
        if !plan.valid {
            return Err(GameError::InvalidConstruction(
                plan.reason.unwrap_or_else(|| "车站升级方案无效".to_owned()),
            ));
        }
        if !quote.affordable {
            return Err(GameError::InsufficientFunds {
                required: quote.total_cost,
                available: self.money,
            });
        }
        let existing_node_id = self
            .infrastructure
            .station(station_id)
            .map(|station| station.node_id)
            .ok_or_else(|| GameError::InvalidConstruction("车站不存在".to_owned()))?;
        self.apply_demolition(&demolition);
        self.spend(quote.total_cost)?;
        let station = self
            .infrastructure
            .station_mut(station_id)
            .ok_or_else(|| GameError::InvalidConstruction("车站不存在".to_owned()))?;
        station.form = plan.form;
        station.template_id = plan.template_id.clone();
        station.platform_length_cars = plan.platform_length_cars;
        station.line_capacity = plan.line_capacity;
        station.platform_groups = plan.platform_groups.clone();
        station.total_tracks = plan.total_tracks;
        station.terminal = plan.terminal;
        self.infrastructure.reassign_station_tracks(station_id);
        self.sync_stats();
        self.last_event = Some(format!(
            "车站“{}”升级完成：{} 股道，可接入 {} 条线路，站台 {} 节",
            quote.name, plan.total_tracks, plan.line_capacity, plan.platform_length_cars
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(StationOutcome {
            station_id,
            node_id: existing_node_id,
            total_cost: quote.total_cost,
            demolition_count: quote.demolition_count,
            displaced_residents: quote.displaced_residents,
            displaced_jobs: quote.displaced_jobs,
        })
    }

    fn plan_station_upgrade(
        &self,
        station_id: u32,
        request: &StationPlanRequest,
    ) -> Result<
        (
            StationEngineeringPlan,
            StationQuote,
            crate::city::DemolitionQuote,
        ),
        GameError,
    > {
        let existing = self
            .infrastructure
            .station(station_id)
            .cloned()
            .ok_or_else(|| GameError::InvalidConstruction(format!("车站 {station_id} 不存在")))?;
        let upgrade_request = StationPlanRequest {
            name: existing.name.clone(),
            x_m: existing.x_m,
            y_m: existing.y_m,
            form: request.form,
            template_id: request.template_id.clone(),
            platform_length_cars: request.platform_length_cars,
            line_capacity: request.line_capacity,
        };
        let mut plan =
            self.infrastructure
                .plan_station(&self.world, &self.config, &upgrade_request);

        let serving_lines = existing.assigned_lines.len() as u8;
        let required_platform = self
            .operations
            .lines
            .iter()
            .filter(|line| line.train_count > 0 && line.stop_station_ids.contains(&station_id))
            .filter_map(|line| line.train_composition.map(|composition| composition.cars))
            .max()
            .unwrap_or(0);
        let mut invalid_reason = None;
        if request.line_capacity < serving_lines {
            invalid_reason = Some(format!(
                "已有 {serving_lines} 条线路停靠，接入线路数不能低于 {serving_lines}"
            ));
        } else if request.platform_length_cars < required_platform {
            invalid_reason = Some(format!("现有列车需要至少 {required_platform} 节站台"));
        } else if request.form != existing.form
            && self.infrastructure.node_degree(existing.node_id) > 0
        {
            invalid_reason = Some("车站已接入轨道，不能更换站体形态".to_owned());
        }
        if let Some(reason) = invalid_reason {
            plan.valid = false;
            plan.reason = Some(reason);
            plan.engineering_cost = 0.0;
        }

        let old_cost = self
            .config
            .station_templates
            .get(&existing.template_id)
            .map(|template| {
                station_cost(
                    &self.config,
                    template,
                    existing.platform_length_cars,
                    existing.line_capacity,
                )
            })
            .unwrap_or(0.0);
        let new_cost = self
            .config
            .station_templates
            .get(&request.template_id)
            .map(|template| {
                station_cost(
                    &self.config,
                    template,
                    request.platform_length_cars,
                    request.line_capacity,
                )
            })
            .unwrap_or(0.0);
        let engineering_cost = if plan.valid {
            (new_cost - old_cost).max(0.0)
        } else {
            0.0
        };
        let demolition = if plan.valid {
            self.city.demolition_quote(
                &self.world,
                std::slice::from_ref(&plan.footprint),
                self.config.construction.demolition_compensation_multiplier,
            )
        } else {
            Default::default()
        };
        let total_cost = engineering_cost + demolition.cost;
        let affordable = self.can_afford(total_cost);
        let reason = plan.reason.clone().or_else(|| {
            if !affordable {
                Some("资金不足".to_owned())
            } else {
                None
            }
        });
        let quote = StationQuote {
            mode: "upgrade".to_owned(),
            station_id: Some(station_id),
            name: existing.name,
            x_m: existing.x_m,
            y_m: existing.y_m,
            form: request.form,
            template_id: request.template_id.clone(),
            platform_length_cars: request.platform_length_cars,
            line_capacity: request.line_capacity,
            valid: plan.valid,
            reason,
            engineering_cost,
            demolition_cost: demolition.cost,
            demolition_count: demolition.building_ids.len() as u32,
            displaced_residents: demolition.residents,
            displaced_jobs: demolition.jobs,
            total_cost,
            affordable,
            footprint_radius_m: plan.footprint.radius_m,
        };
        Ok((plan, quote, demolition))
    }

    pub fn preview_track(&self, request: &TrackPlanRequest) -> Result<TrackQuote, GameError> {
        let plan = self
            .infrastructure
            .plan_track(&self.world, &self.config, request);
        let demolition = if plan.valid {
            self.city.demolition_quote(
                &self.world,
                &plan.demolition_areas,
                self.config.construction.demolition_compensation_multiplier,
            )
        } else {
            Default::default()
        };
        let total_cost = plan.engineering_cost + demolition.cost;
        let affordable = self.can_afford(total_cost);
        let reason = plan.reason.or_else(|| {
            if !affordable {
                Some("资金不足".to_owned())
            } else {
                None
            }
        });
        Ok(TrackQuote {
            from_node_id: plan.from_node_id,
            target_node_id: plan.target_node_id,
            target_x_m: request.target_x_m.max(0.0),
            target_y_m: request.target_y_m.max(0.0),
            requested_mode: plan.requested_mode,
            resolved_mode: plan.resolved_mode,
            valid: plan.valid,
            reason,
            from: plan.from,
            to: plan.to,
            control1: plan.control1,
            control2: plan.control2,
            start_heading_rad: plan.start_heading_rad,
            end_heading_rad: plan.end_heading_rad,
            length_m: plan.length_m,
            engineering_cost: plan.engineering_cost,
            demolition_cost: demolition.cost,
            demolition_count: demolition.building_ids.len() as u32,
            total_cost,
            affordable,
            pier_count: plan.pier_count,
            allowed_modes: plan.allowed_modes,
            tunnel_layer: plan.tunnel_layer,
        })
    }

    pub fn build_track(&mut self, request: &TrackPlanRequest) -> Result<TrackOutcome, GameError> {
        if self.settlement.is_none() {
            return Err(GameError::InvalidConstruction(
                "请先建立初始聚落，再铺设轨道".to_owned(),
            ));
        }
        let from_node_id = request.from_node_id;
        let target_node_id = request.target_node_id;
        let plan = self
            .infrastructure
            .plan_track(&self.world, &self.config, request);
        if !plan.valid {
            return Err(GameError::InvalidConstruction(
                plan.reason.unwrap_or_else(|| "轨道方案无效".to_owned()),
            ));
        }
        let demolition = self.city.demolition_quote(
            &self.world,
            &plan.demolition_areas,
            self.config.construction.demolition_compensation_multiplier,
        );
        let total_cost = plan.engineering_cost + demolition.cost;
        if !self.can_afford(total_cost) {
            return Err(GameError::InsufficientFunds {
                required: total_cost,
                available: self.money,
            });
        }
        self.apply_demolition(&demolition);
        self.spend(total_cost)?;

        let to_node_id = match plan.target_node_id {
            Some(node_id) => node_id,
            None => self.infrastructure.create_free_node(
                plan.to.x,
                plan.to.y,
                Some(plan.end_heading_rad),
            ),
        };
        if self
            .infrastructure
            .node(from_node_id)
            .is_some_and(|node| node.heading_rad.is_none())
        {
            self.infrastructure
                .set_node_heading(from_node_id, plan.start_heading_rad);
        }
        if target_node_id.is_some()
            && self
                .infrastructure
                .node(to_node_id)
                .is_some_and(|node| node.heading_rad.is_none())
        {
            self.infrastructure
                .set_node_heading(to_node_id, plan.end_heading_rad);
        }
        let edge = self
            .infrastructure
            .commit_edge(&plan, to_node_id, total_cost);
        let resolved_mode = edge.resolved_mode;
        self.operations
            .rebuild_all_routes(&mut self.infrastructure, &self.config);
        self.sync_stats();
        self.last_event = Some(format!(
            "轨道建成：{:.2} km，结构 {}，总费用 ¥{:.1}M",
            plan.length_m / 1_000.0,
            mode_label(resolved_mode),
            total_cost / 1_000_000.0
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(TrackOutcome {
            edge_id: edge.id,
            from_node_id,
            to_node_id,
            resolved_mode,
            length_m: plan.length_m,
            total_cost,
            demolition_count: demolition.building_ids.len() as u32,
        })
    }

    pub fn add_track_node(&mut self, x_m: f64, y_m: f64) -> Result<u32, GameError> {
        if self.settlement.is_none() {
            return Err(GameError::InvalidConstruction(
                "请先建立初始聚落，再放置轨道节点".to_owned(),
            ));
        }
        let Some((cell_x, cell_y)) = self.world.world_to_cell(x_m, y_m) else {
            return Err(GameError::OutOfBounds);
        };
        if self.world.water_at(cell_x, cell_y) != crate::world::WaterKind::None {
            return Err(GameError::InvalidConstruction(
                "自由轨道节点不能落在水面；桥梁会在两端陆地节点之间自动跨越".to_owned(),
            ));
        }
        let cost = self.config.construction.node_cost;
        self.spend(cost)?;
        let node_id = self.infrastructure.create_free_node(x_m, y_m, None);
        self.sync_stats();
        self.last_event = Some("已放置轨道节点，继续移动鼠标并点击终点".to_owned());
        self.revision = self.revision.wrapping_add(1);
        Ok(node_id)
    }

    pub fn set_node_heading(
        &mut self,
        node_id: u32,
        heading_degrees: f64,
    ) -> Result<(), GameError> {
        if !heading_degrees.is_finite() {
            return Err(GameError::InvalidHeading);
        }
        if self.infrastructure.node(node_id).is_none() {
            return Err(GameError::UnknownNode(node_id));
        }
        if self.infrastructure.node_degree(node_id) > 0 {
            return Err(GameError::NodeHeadingLocked);
        }
        let radians = heading_degrees.to_radians();
        self.infrastructure.set_node_heading(node_id, radians);
        self.last_event = Some(format!("轨道节点 {node_id} 方向已调整"));
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn create_line(&mut self, name: &str, color: &str) -> u32 {
        let line_id = self.operations.create_line(name, color);
        self.last_event = Some(format!(
            "已创建线路 #{line_id}，请在地图上依次添加站点或经由节点"
        ));
        self.revision = self.revision.wrapping_add(1);
        self.sync_stats();
        line_id
    }

    pub fn add_line_waypoint(
        &mut self,
        line_id: u32,
        node_id: u32,
    ) -> Result<LineMutationOutcome, GameError> {
        let outcome = self.operations.add_line_waypoint(
            line_id,
            node_id,
            &mut self.infrastructure,
            &self.config,
        )?;
        self.sync_stats();
        self.last_event = Some(if outcome.valid {
            format!(
                "线路 #{line_id} 已更新，共 {} 个路径点",
                outcome.waypoint_count
            )
        } else {
            format!(
                "线路 #{line_id} 已更新：{}",
                outcome
                    .error
                    .clone()
                    .unwrap_or_else(|| "等待继续添加路径点".to_owned())
            )
        });
        self.revision = self.revision.wrapping_add(1);
        Ok(outcome)
    }

    pub fn remove_last_line_waypoint(
        &mut self,
        line_id: u32,
    ) -> Result<LineMutationOutcome, GameError> {
        let outcome = self.operations.remove_last_line_waypoint(
            line_id,
            &mut self.infrastructure,
            &self.config,
        )?;
        self.sync_stats();
        self.last_event = Some(format!("已删除线路 #{line_id} 的最后一个路径点"));
        self.revision = self.revision.wrapping_add(1);
        Ok(outcome)
    }

    pub fn clear_line(&mut self, line_id: u32) -> Result<LineMutationOutcome, GameError> {
        let outcome = self.operations.clear_line_waypoints(
            line_id,
            &mut self.infrastructure,
            &self.config,
        )?;
        self.sync_stats();
        self.last_event = Some(format!("线路 #{line_id} 已清空"));
        self.revision = self.revision.wrapping_add(1);
        Ok(outcome)
    }

    pub fn set_line_loop(
        &mut self,
        line_id: u32,
        closed_loop: bool,
    ) -> Result<LineMutationOutcome, GameError> {
        let outcome = self.operations.set_line_loop(
            line_id,
            closed_loop,
            &mut self.infrastructure,
            &self.config,
        )?;
        self.sync_stats();
        self.last_event = Some(if closed_loop {
            format!("线路 #{line_id} 已闭合为环线")
        } else {
            format!("线路 #{line_id} 已改为折返运行")
        });
        self.revision = self.revision.wrapping_add(1);
        Ok(outcome)
    }

    pub fn set_line_service(
        &mut self,
        line_id: u32,
        composition: &str,
        train_count: u32,
    ) -> Result<ServicePlan, GameError> {
        let composition = TrainComposition::parse(composition)?;
        let plan = self.operations.plan_line_service(
            line_id,
            composition,
            train_count,
            &self.infrastructure,
            &self.config,
        )?;
        if plan.cost_delta > 0.0 {
            self.spend(plan.cost_delta)?;
        } else if plan.cost_delta < 0.0 && self.budget_mode == BudgetMode::Budget {
            self.money += -plan.cost_delta;
        }
        self.operations
            .apply_line_service(&plan, &self.infrastructure, &self.config)?;
        self.sync_stats();
        self.last_event = Some(format!(
            "线路 #{line_id} 配置 {} × {} 列，资金变动 ¥{:.1}M",
            plan.composition.label(),
            plan.train_count,
            plan.cost_delta / 1_000_000.0
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(plan)
    }

    pub fn set_line_platform(
        &mut self,
        line_id: u32,
        station_id: u32,
        track: u8,
    ) -> Result<(), GameError> {
        self.operations
            .set_line_platform(line_id, station_id, track, &mut self.infrastructure)?;
        self.last_event = Some(format!(
            "线路 #{line_id} 在车站 #{station_id} 调整到股道 {}",
            track + 1
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn set_edge_direction(&mut self, edge_id: u32, direction: &str) -> Result<(), GameError> {
        let direction = match direction {
            "bidirectional" => EdgeDirection::Bidirectional,
            "forward" => EdgeDirection::Forward,
            "backward" => EdgeDirection::Backward,
            _ => return Err(GameError::UnknownEdgeDirection(direction.to_owned())),
        };
        if !self.infrastructure.set_edge_direction(edge_id, direction) {
            return Err(GameError::InvalidConstruction(format!(
                "轨道段 {edge_id} 不存在"
            )));
        }
        self.operations
            .rebuild_all_routes(&mut self.infrastructure, &self.config);
        self.last_event = Some(format!("轨道段 #{edge_id} 的运行方向已更新"));
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn set_edge_priority(&mut self, edge_id: u32, priority: u8) -> Result<(), GameError> {
        if !self.infrastructure.set_edge_priority(edge_id, priority) {
            return Err(GameError::InvalidConstruction(format!(
                "轨道段 {edge_id} 不存在"
            )));
        }
        self.operations
            .rebuild_all_routes(&mut self.infrastructure, &self.config);
        self.last_event = Some(format!(
            "轨道段 #{edge_id} 道岔优先级设为 {}",
            priority.min(5)
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn remove_station(&mut self, station_id: u32) -> Result<DemolitionOutcome, GameError> {
        let station = self
            .infrastructure
            .station(station_id)
            .cloned()
            .ok_or_else(|| GameError::InvalidConstruction(format!("车站 {station_id} 不存在")))?;
        let node_id = station.node_id;
        self.operations.remove_station_waypoints(station_id);
        let removed_edges = self.remove_edges_for_node(node_id);
        self.infrastructure.remove_station(station_id);
        self.infrastructure.remove_node(node_id);
        self.operations
            .rebuild_all_routes(&mut self.infrastructure, &self.config);
        let base_cost = self.config.construction.station_base_cost
            + self.config.construction.platform_car_cost * station.platform_length_cars as f64
            + self.config.construction.line_capacity_unit_cost
                * station.line_capacity.saturating_sub(1) as f64;
        let refund = self.apply_refund(base_cost * 0.35);
        self.sync_stats();
        self.last_event = Some(format!(
            "已拆除车站“{}”，返还 ¥{:.1}M",
            station.name,
            refund / 1_000_000.0
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(DemolitionOutcome {
            target_kind: "station".to_owned(),
            target_id: station_id,
            removed_edges,
            refund,
        })
    }

    pub fn remove_track_edge(&mut self, edge_id: u32) -> Result<DemolitionOutcome, GameError> {
        let edge = self
            .infrastructure
            .remove_edge(edge_id)
            .ok_or_else(|| GameError::InvalidConstruction(format!("轨道段 {edge_id} 不存在")))?;
        self.infrastructure.prune_free_nodes();
        self.operations
            .rebuild_all_routes(&mut self.infrastructure, &self.config);
        let refund = self.apply_refund(edge.cost * 0.25);
        self.sync_stats();
        self.last_event = Some(format!(
            "已拆除轨道段 #{edge_id}，返还 ¥{:.1}M",
            refund / 1_000_000.0
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(DemolitionOutcome {
            target_kind: "edge".to_owned(),
            target_id: edge_id,
            removed_edges: vec![edge_id],
            refund,
        })
    }

    pub fn remove_track_node(&mut self, node_id: u32) -> Result<DemolitionOutcome, GameError> {
        let node = self
            .infrastructure
            .node(node_id)
            .cloned()
            .ok_or(GameError::UnknownNode(node_id))?;
        if node.station_id.is_some() {
            return Err(GameError::InvalidConstruction(
                "这是车站节点，请拆除整座车站".to_owned(),
            ));
        }
        let removed_edges = self.edge_ids_for_node(node_id);
        let removed_cost: f64 = removed_edges
            .iter()
            .filter_map(|edge_id| self.infrastructure.edge(*edge_id))
            .map(|edge| edge.cost)
            .sum();
        for edge_id in &removed_edges {
            self.infrastructure.remove_edge(*edge_id);
        }
        self.infrastructure.remove_node(node_id);
        self.infrastructure.prune_free_nodes();
        self.operations
            .rebuild_all_routes(&mut self.infrastructure, &self.config);
        let refund =
            self.apply_refund(self.config.construction.node_cost * 0.25 + removed_cost * 0.25);
        self.sync_stats();
        self.last_event = Some(format!(
            "已拆除轨道节点 #{node_id}，返还 ¥{:.1}M",
            refund / 1_000_000.0
        ));
        self.revision = self.revision.wrapping_add(1);
        Ok(DemolitionOutcome {
            target_kind: "node".to_owned(),
            target_id: node_id,
            removed_edges,
            refund,
        })
    }

    pub fn delete_line(&mut self, line_id: u32) -> Result<DemolitionOutcome, GameError> {
        if self.operations.line(line_id).is_none() {
            return Err(GameError::Operation(
                crate::operations::OperationError::UnknownLine(line_id),
            ));
        }
        self.operations
            .delete_line(line_id, &mut self.infrastructure);
        self.sync_stats();
        self.last_event = Some(format!("已删除线路 #{line_id}"));
        self.revision = self.revision.wrapping_add(1);
        Ok(DemolitionOutcome {
            target_kind: "line".to_owned(),
            target_id: line_id,
            removed_edges: Vec::new(),
            refund: 0.0,
        })
    }

    fn edge_ids_for_node(&self, node_id: u32) -> Vec<u32> {
        self.infrastructure
            .edges
            .iter()
            .filter(|edge| edge.from_node_id == node_id || edge.to_node_id == node_id)
            .map(|edge| edge.id)
            .collect()
    }

    fn remove_edges_for_node(&mut self, node_id: u32) -> Vec<u32> {
        let edge_ids = self.edge_ids_for_node(node_id);
        for edge_id in &edge_ids {
            self.infrastructure.remove_edge(*edge_id);
        }
        edge_ids
    }

    fn apply_refund(&mut self, amount: f64) -> f64 {
        let amount = amount.max(0.0).round();
        if self.budget_mode == BudgetMode::Budget {
            self.money += amount;
        }
        amount
    }

    pub fn advance_ms(&mut self, delta_ms: u64) -> bool {
        let clamped = delta_ms.min(10_000);
        self.accumulator_ms = self.accumulator_ms.saturating_add(clamped);
        let mut stepped = false;
        while self.accumulator_ms >= FIXED_STEP_MS {
            self.accumulator_ms -= FIXED_STEP_MS;
            self.step();
            stepped = true;
        }
        stepped
    }

    fn step(&mut self) {
        self.elapsed_ms = self.elapsed_ms.saturating_add(FIXED_STEP_MS);
        if self.settlement.is_none() {
            return;
        }
        let game_day = self.elapsed_ms / GAME_DAY_MS;
        let game_month = game_day / GAME_MONTH_DAYS;
        if game_month > self.last_finance_month {
            self.last_finance_month = game_month;
            let subsidy = self.config.economy.monthly_subsidy;
            let maintenance = self.monthly_maintenance();
            let fare = self.month_fare_revenue;
            let net = fare + subsidy - maintenance;
            if self.budget_mode == BudgetMode::Budget {
                self.money += net;
            }
            let net_text = if net >= 0.0 {
                format!("+¥{:.2}M", net / 1_000_000.0)
            } else {
                format!("-¥{:.2}M", -net / 1_000_000.0)
            };
            self.last_event = Some(format!(
                "第 {} 月结算：票款 +¥{:.2}M，补贴 +¥{:.2}M，维护 -¥{:.2}M，净额 {}{}",
                game_month,
                fare / 1_000_000.0,
                subsidy / 1_000_000.0,
                maintenance / 1_000_000.0,
                net_text,
                if self.budget_mode == BudgetMode::Unlimited {
                    "（无限资金）"
                } else {
                    ""
                }
            ));
            self.month_fare_revenue = 0.0;
            self.month_completed_trips = 0;
            self.revision = self.revision.wrapping_add(1);
        }
        if game_day > self.city.last_growth_day {
            self.growth_step(game_day);
        }
        let report = step_operations(
            &mut self.operations,
            &self.city,
            &self.infrastructure,
            &self.config,
            &self.world,
            FIXED_STEP_MS as f64 / 1_000.0,
            self.elapsed_ms,
        );
        if report.fare_revenue > 0.0 {
            if self.budget_mode == BudgetMode::Budget {
                self.money += report.fare_revenue;
            }
            self.month_fare_revenue += report.fare_revenue;
        }
        self.month_completed_trips = self
            .month_completed_trips
            .saturating_add(report.completed_trips as u64);
        self.sync_dynamic_stats();
        if report.completed_trips > 0 || report.new_passengers > 0 {
            if report.completed_trips > 0 {
                self.last_event = Some(format!(
                    "完成 {} 次出行，票款收入 ¥{:.0}，平均候车 {:.0}s",
                    report.completed_trips, report.fare_revenue, report.average_wait_seconds
                ));
            }
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn growth_step(&mut self, game_day: u64) {
        let anchors = self.growth_anchors();
        let blocked = self.growth_blocked_areas();
        let report: CityGrowthReport =
            self.city
                .growth_tick(&self.world, &anchors, &blocked, game_day, self.seed);
        if report.spawned > 0 || report.upgraded > 0 || report.buildings != self.stats.buildings {
            self.sync_stats();
            self.last_event = Some(format!(
                "城市生长：新增 {} 座建筑，升级 {} 座；人口 {}，岗位 {}",
                report.spawned, report.upgraded, report.population, report.jobs
            ));
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn growth_anchors(&self) -> Vec<GrowthAnchor> {
        self.infrastructure
            .stations
            .iter()
            .map(|station| GrowthAnchor {
                x_m: station.x_m,
                y_m: station.y_m,
                service_weight: 1.0
                    + station.line_capacity as f64 * 0.08
                    + station.total_tracks as f64 * 0.04
                    + station.assigned_lines.len() as f64 * 0.10
                    + self
                        .operations
                        .lines
                        .iter()
                        .filter(|line| {
                            line.valid
                                && line.train_count > 0
                                && line.stop_station_ids.contains(&station.id)
                        })
                        .count() as f64
                        * 0.18,
            })
            .collect()
    }

    fn growth_blocked_areas(&self) -> Vec<BlockedArea> {
        let mut areas = Vec::new();
        for station in &self.infrastructure.stations {
            let radius = self
                .config
                .station_templates
                .get(&station.template_id)
                .map(|template| {
                    92.0 + template.tracks as f64 * 14.0 + station.platform_length_cars as f64 * 7.0
                })
                .unwrap_or(150.0);
            areas.push(BlockedArea {
                x_m: station.x_m,
                y_m: station.y_m,
                radius_m: radius,
            });
        }
        let step = 180.0;
        for edge in &self.infrastructure.edges {
            let (Some(from), Some(to)) = (
                self.infrastructure.node(edge.from_node_id),
                self.infrastructure.node(edge.to_node_id),
            ) else {
                continue;
            };
            let p0 = Point::new(from.x_m, from.y_m);
            let p3 = Point::new(to.x_m, to.y_m);
            for point in
                sample_control_curve(p0, edge.control1, edge.control2, p3, edge.length_m, step)
            {
                areas.push(BlockedArea {
                    x_m: point.x,
                    y_m: point.y,
                    radius_m: self.config.construction.track_half_width_m + 35.0,
                });
            }
        }
        areas
    }

    pub fn surface_rgba(&self) -> Vec<u8> {
        self.world.surface_rgba(&self.config)
    }

    pub fn geology_rgba(&self) -> Vec<u8> {
        self.world.geology_rgba(&self.config)
    }

    pub fn goal_snapshot(&self) -> GoalSnapshot {
        let preset: &GoalPreset = self
            .config
            .goals
            .get(&self.goal_key)
            .expect("创建游戏时已验证目标预设");
        let objectives: Vec<ObjectiveProgress> = preset
            .objectives
            .iter()
            .map(|objective| {
                let current = self.objective_value(&objective.kind);
                let mut completed = match objective.comparison.as_str() {
                    "atMost" => current <= objective.target,
                    _ => current >= objective.target,
                };
                if objective.kind == "averageWaitSeconds" && self.operations.completed_trips == 0 {
                    completed = false;
                }
                ObjectiveProgress {
                    kind: objective.kind.clone(),
                    target: objective.target,
                    comparison: objective.comparison.clone(),
                    current,
                    completed,
                }
            })
            .collect();
        let completed = objectives.iter().all(|objective| objective.completed);
        GoalSnapshot {
            key: self.goal_key.clone(),
            label: preset.label.clone(),
            objectives,
            completed,
        }
    }

    fn served_population(&self) -> u32 {
        let active_stations: Vec<(f64, f64)> = self
            .infrastructure
            .stations
            .iter()
            .filter(|station| {
                self.operations.lines.iter().any(|line| {
                    line.valid
                        && line.train_count > 0
                        && line.stop_station_ids.contains(&station.id)
                })
            })
            .map(|station| (station.x_m, station.y_m))
            .collect();
        if active_stations.is_empty() {
            return 0;
        }
        self.city
            .buildings
            .iter()
            .filter(|building| {
                active_stations
                    .iter()
                    .any(|(x, y)| (building.x_m - x).hypot(building.y_m - y) <= 1_200.0)
            })
            .map(|building| building.residents)
            .sum()
    }

    fn objective_value(&self, kind: &str) -> f64 {
        match kind {
            "servedPopulation" => self.served_population() as f64,
            "hospitalCoverage" => self.stats.hospital_coverage,
            "completedTrips" => self.stats.completed_trips as f64,
            "averageWaitSeconds" => self.stats.average_wait_seconds,
            _ => 0.0,
        }
    }

    fn can_afford(&self, cost: f64) -> bool {
        self.budget_mode == BudgetMode::Unlimited || cost <= self.money + 0.5
    }

    fn spend(&mut self, cost: f64) -> Result<(), GameError> {
        if self.budget_mode == BudgetMode::Unlimited {
            return Ok(());
        }
        if cost > self.money + 0.5 {
            return Err(GameError::InsufficientFunds {
                required: cost,
                available: self.money,
            });
        }
        self.money = (self.money - cost).max(0.0);
        Ok(())
    }

    fn apply_demolition(&mut self, quote: &crate::city::DemolitionQuote) {
        if quote.building_ids.is_empty() {
            return;
        }
        self.city.apply_demolition(quote);
    }

    fn monthly_maintenance(&self) -> f64 {
        let station_cost =
            self.infrastructure.stations.len() as f64 * STATION_MAINTENANCE_PER_MONTH;
        let track_km: f64 = self
            .infrastructure
            .edges
            .iter()
            .map(|edge| edge.length_m)
            .sum::<f64>()
            / 1_000.0;
        let train_cars: f64 = self
            .operations
            .trains
            .iter()
            .map(|train| train.composition.cars as f64)
            .sum();
        (station_cost
            + track_km * TRACK_MAINTENANCE_PER_KM_MONTH
            + train_cars * TRAIN_MAINTENANCE_PER_CAR_MONTH)
            .round()
    }

    fn sync_dynamic_stats(&mut self) {
        self.stats.stations = self.infrastructure.stations.len() as u32;
        self.stats.track_edges = self.infrastructure.edges.len() as u32;
        self.stats.track_nodes = self.infrastructure.nodes.len() as u32;
        self.stats.lines = self.operations.lines.len() as u32;
        self.stats.trains = self.operations.trains.len() as u32;
        self.stats.active_passengers = self.operations.passengers.len() as u32;
        self.stats.completed_trips = self.operations.completed_trips;
        self.stats.average_wait_seconds = if self.operations.completed_trips > 0 {
            self.operations.total_wait_seconds / self.operations.completed_trips as f64
        } else {
            0.0
        };
    }

    fn sync_stats(&mut self) {
        let summary: CitySummary = self.city.summary();
        self.stats.population = summary.population;
        self.stats.jobs = summary.jobs;
        self.stats.buildings = summary.buildings;
        self.stats.hospital_coverage = summary.hospital_coverage;
        self.sync_dynamic_stats();
    }
}

fn mode_label(mode: StructureMode) -> &'static str {
    match mode {
        StructureMode::Auto => "自动",
        StructureMode::Ground => "地面",
        StructureMode::Elevated => "高架/桥梁",
        StructureMode::Tunnel => "隧道",
    }
}

fn building_kind_code(kind: crate::city::BuildingKind) -> u8 {
    match kind {
        crate::city::BuildingKind::Residential => 0,
        crate::city::BuildingKind::Workplace => 1,
        crate::city::BuildingKind::Mall => 2,
        crate::city::BuildingKind::Hospital => 3,
    }
}

fn station_form_code(form: StationForm) -> u8 {
    match form {
        StationForm::Ground => 0,
        StationForm::Elevated => 1,
        StationForm::Underground => 2,
    }
}

fn structure_mode_code(mode: StructureMode) -> u8 {
    match mode {
        StructureMode::Auto => 0,
        StructureMode::Ground => 1,
        StructureMode::Elevated => 2,
        StructureMode::Tunnel => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WaterKind;

    fn station_request(
        name: &str,
        x_m: f64,
        y_m: f64,
        form: StationForm,
        template_id: &str,
        platform_length_cars: u8,
        line_capacity: u8,
    ) -> StationPlanRequest {
        StationPlanRequest {
            name: name.to_owned(),
            x_m,
            y_m,
            form,
            template_id: template_id.to_owned(),
            platform_length_cars,
            line_capacity,
        }
    }

    fn track_request(
        from_node_id: u32,
        target_x_m: f64,
        target_y_m: f64,
        target_node_id: Option<u32>,
        requested_mode: StructureMode,
    ) -> TrackPlanRequest {
        TrackPlanRequest {
            from_node_id,
            target_x_m,
            target_y_m,
            target_node_id,
            requested_mode,
            start_heading_override_rad: None,
            end_heading_override_rad: None,
        }
    }

    #[test]
    fn creates_snapshot_for_both_map_presets() {
        let local = GameState::new(1, "local", "budget", "sandbox").unwrap();
        assert_eq!(local.snapshot().grid_size, 512);
        assert!(local.snapshot().stations.is_empty());
        let metro = GameState::new(1, "metro", "unlimited", "sandbox").unwrap();
        assert_eq!(metro.snapshot().grid_size, 1024);
        assert!(metro.snapshot().funds_unlimited);
    }

    #[test]
    fn settlement_initializes_city_and_grows_only_after_time_passes() {
        let mut state = GameState::new(19, "local", "unlimited", "sandbox").unwrap();
        let site_id = state
            .world
            .candidates
            .iter()
            .find_map(|candidate| {
                state
                    .preview_station(&station_request(
                        "初始站",
                        candidate.x_m,
                        candidate.y_m,
                        StationForm::Ground,
                        "island2",
                        6,
                        2,
                    ))
                    .ok()
                    .filter(|quote| quote.valid)
                    .map(|_| candidate.id)
            })
            .expect("应存在能建地面站的候选聚落");
        state.settle(site_id).unwrap();
        let site = state.settlement.clone().unwrap();
        assert!(state.city.buildings.len() >= 10);
        assert_eq!(
            state.snapshot().stats.population,
            state.city.summary().population
        );
        state
            .build_station(&station_request(
                "初始站",
                site.x_m,
                site.y_m,
                StationForm::Ground,
                "island2",
                6,
                3,
            ))
            .unwrap();
        let after_station = state.city.buildings.len();
        for _ in 0..24 {
            state.advance_ms(10_000);
        }
        assert!(
            state.city.buildings.len() > after_station,
            "站点建成后城市应随游戏日增长"
        );
        assert!(
            state
                .city
                .buildings
                .iter()
                .any(|building| building.kind == crate::city::BuildingKind::Hospital),
            "人口达到门槛后应出现医院"
        );
        assert!(state.snapshot().stats.stations == 1);
    }

    #[test]
    fn station_line_capacity_is_independent_from_platform_tracks_and_length() {
        let state = GameState::new(31, "local", "budget", "sandbox").unwrap();
        let candidate = state
            .world
            .candidates
            .iter()
            .find(|candidate| {
                state
                    .preview_station(&station_request(
                        "测试站",
                        candidate.x_m,
                        candidate.y_m,
                        StationForm::Ground,
                        "island2",
                        4,
                        1,
                    ))
                    .is_ok_and(|quote| quote.valid)
            })
            .unwrap();
        let small = state
            .preview_station(&station_request(
                "小站",
                candidate.x_m,
                candidate.y_m,
                StationForm::Ground,
                "island2",
                4,
                1,
            ))
            .unwrap();
        let large = state
            .preview_station(&station_request(
                "大站",
                candidate.x_m,
                candidate.y_m,
                StationForm::Ground,
                "island2",
                8,
                6,
            ))
            .unwrap();
        assert!(small.valid && large.valid);
        assert!(large.engineering_cost > small.engineering_cost);
        assert_eq!(small.line_capacity, 1);
        assert_eq!(large.line_capacity, 6);
        assert_eq!(small.template_id, "island2");
    }

    #[test]
    fn free_track_nodes_and_curved_edges_can_be_built_after_survey() {
        let mut state = GameState::new(41, "local", "unlimited", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        state
            .survey_circle(candidate.x_m, candidate.y_m, 2_000.0)
            .unwrap();
        let from = state.add_track_node(candidate.x_m, candidate.y_m).unwrap();
        let directions = [
            (1.0, 0.0),
            (0.707, 0.707),
            (0.0, 1.0),
            (-0.707, 0.707),
            (-1.0, 0.0),
            (-0.707, -0.707),
            (0.0, -1.0),
            (0.707, -0.707),
        ];
        let mut chosen = None;
        for distance in [320.0, 480.0, 660.0] {
            for (dx, dy) in directions {
                let tx = candidate.x_m + dx * distance;
                let ty = candidate.y_m + dy * distance;
                let quote = state
                    .preview_track(&track_request(from, tx, ty, None, StructureMode::Ground))
                    .unwrap();
                if quote.valid {
                    chosen = Some((tx, ty, quote));
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let (tx, ty, quote) = chosen.expect("探测后的聚落附近应能铺设地面轨道");
        assert!(quote.length_m >= 250.0);
        let outcome = state
            .build_track(&track_request(from, tx, ty, None, StructureMode::Ground))
            .unwrap();
        assert_eq!(outcome.from_node_id, from);
        assert_ne!(outcome.to_node_id, from);
        assert_eq!(state.infrastructure.edges.len(), 1);
        assert!(state
            .infrastructure
            .node(from)
            .unwrap()
            .heading_rad
            .is_some());
        assert!(state.snapshot().track_edges.len() == 1);
        let removal = state.remove_track_edge(outcome.edge_id).unwrap();
        assert_eq!(removal.target_kind, "edge");
        assert!(state.infrastructure.edges.is_empty());
        assert!(state.infrastructure.nodes.is_empty());
        assert!(state.snapshot().track_edges.is_empty());
    }

    #[test]
    fn tunnel_preview_rejects_unsurveyed_ground() {
        let mut state = GameState::new(53, "local", "unlimited", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        let (cx, cy) = state
            .world
            .world_to_cell(candidate.x_m, candidate.y_m)
            .unwrap();
        let mut pair = None;
        for radius in 8..24 {
            for dx in 6..18 {
                let x1 = cx as i32 + dx;
                let y1 = cy as i32;
                let x2 = x1 + 12;
                if x1 < 0
                    || y1 < 0
                    || x2 >= state.world.grid() as i32
                    || y1 >= state.world.grid() as i32
                {
                    continue;
                }
                let clear = (x1..=x2)
                    .all(|x| state.world.water_at(x as usize, y1 as usize) == WaterKind::None);
                if clear {
                    pair = Some((x1 as usize, y1 as usize, x2 as usize));
                    break;
                }
            }
            if pair.is_some() {
                break;
            }
            let _ = radius;
        }
        let (x1, y1, x2) = pair.expect("应能找到一段无水陆地");
        let (ax, ay) = state.world.cell_center_m(x1, y1);
        let (bx, by) = state.world.cell_center_m(x2, y1);
        let from = state.add_track_node(ax, ay).unwrap();
        let quote = state
            .preview_track(&track_request(from, bx, by, None, StructureMode::Tunnel))
            .unwrap();
        assert!(!quote.valid);
        assert!(quote
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("未探明")));
    }

    #[test]
    fn surveyed_rock_mass_supports_tunnel_and_elevated_segments() {
        let mut state = GameState::new(73, "local", "unlimited", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        let n = state.world.grid();
        let mut pair = None;
        'outer: for y in (8..n - 8).step_by(3) {
            for x in (8..n - 40).step_by(3) {
                let clear = (x..x + 12).all(|cx| {
                    let idx = state.world.index(cx, y);
                    state.world.water_at(cx, y) == WaterKind::None
                        && state.world.tunnel_layer[idx] != crate::world::NO_LAYER
                });
                if clear {
                    pair = Some((x, y, x + 11));
                    break 'outer;
                }
            }
        }
        let (x1, y1, x2) = pair.expect("世界应至少有一段连续的隧道适用岩体");
        let (ax, ay) = state.world.cell_center_m(x1, y1);
        let (bx, by) = state.world.cell_center_m(x2, y1);
        let (mid_x, mid_y) = state.world.cell_center_m((x1 + x2) / 2, y1);
        state.survey_circle(mid_x, mid_y, 700.0).unwrap();
        let from = state.add_track_node(ax, ay).unwrap();
        let tunnel = state
            .preview_track(&track_request(from, bx, by, None, StructureMode::Tunnel))
            .unwrap();
        assert!(
            tunnel.valid,
            "连续适用岩体中的已探测区段应可挖隧道: {:?}",
            tunnel.reason
        );

        let elevated = state
            .preview_track(&track_request(from, bx, by, None, StructureMode::Elevated))
            .unwrap();
        assert!(
            elevated.valid,
            "已探明稳定岩体应可作为高架桥墩持力层: {:?}",
            elevated.reason
        );
    }
    #[test]
    fn node_heading_can_be_adjusted_before_second_connection() {
        let mut state = GameState::new(61, "local", "unlimited", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        let node = state.add_track_node(candidate.x_m, candidate.y_m).unwrap();
        state.set_node_heading(node, 35.0).unwrap();
        let heading = state
            .infrastructure
            .node(node)
            .unwrap()
            .heading_rad
            .unwrap();
        assert!((heading.to_degrees() - 35.0).abs() < 1e-6);
    }

    #[test]
    fn line_service_moves_trains_and_completes_passenger_trips() {
        let mut state = GameState::new(83, "local", "unlimited", "sandbox").unwrap();
        let site_id = state
            .world
            .candidates
            .iter()
            .find_map(|candidate| {
                state
                    .preview_station(&station_request(
                        "始发站",
                        candidate.x_m,
                        candidate.y_m,
                        StationForm::Ground,
                        "island2",
                        8,
                        4,
                    ))
                    .ok()
                    .filter(|quote| quote.valid)
                    .map(|_| candidate.id)
            })
            .expect("应存在可建站候选点");
        state.settle(site_id).unwrap();
        let site = state.settlement.clone().unwrap();
        state.survey_circle(site.x_m, site.y_m, 2_500.0).unwrap();
        let first = state
            .build_station(&station_request(
                "始发站",
                site.x_m,
                site.y_m,
                StationForm::Ground,
                "island2",
                8,
                4,
            ))
            .unwrap();

        let directions = [
            (1.0, 0.0),
            (0.707, 0.707),
            (0.0, 1.0),
            (-0.707, 0.707),
            (-1.0, 0.0),
            (-0.707, -0.707),
            (0.0, -1.0),
            (0.707, -0.707),
        ];
        let mut second_node = None;
        'search: for distance in [420.0, 620.0, 820.0, 1_020.0] {
            for (dx, dy) in directions {
                let x = site.x_m + dx * distance;
                let y = site.y_m + dy * distance;
                if x < 300.0
                    || y < 300.0
                    || x > state.world.width_m - 300.0
                    || y > state.world.width_m - 300.0
                {
                    continue;
                }
                let station_request =
                    station_request("终点站", x, y, StationForm::Ground, "island2", 8, 4);
                let quote = state.preview_station(&station_request).unwrap();
                if !quote.valid {
                    continue;
                }
                let second = state.build_station(&station_request).unwrap();
                let track_request = track_request(
                    first.node_id,
                    x,
                    y,
                    Some(second.node_id),
                    StructureMode::Ground,
                );
                let track_quote = state.preview_track(&track_request).unwrap();
                if track_quote.valid {
                    state.build_track(&track_request).unwrap();
                    second_node = Some(second.node_id);
                    break 'search;
                }
            }
        }
        let second_node = second_node.expect("聚落附近应能建设一对可直连的地面站");

        let line_id = state.create_line("测试线", "");
        state.add_line_waypoint(line_id, first.node_id).unwrap();
        let route = state.add_line_waypoint(line_id, second_node).unwrap();
        assert!(route.valid, "线路应形成有效路径: {:?}", route.error);
        assert_eq!(
            state
                .operations
                .line(line_id)
                .unwrap()
                .stop_station_ids
                .len(),
            2
        );
        state.set_line_service(line_id, "8A", 2).unwrap();
        assert_eq!(state.operations.trains.len(), 2);
        assert!(state
            .operations
            .trains
            .iter()
            .all(|train| train.capacity == 2_480));
        let start_positions: Vec<(f64, f64)> = state
            .operations
            .trains
            .iter()
            .map(|train| (train.x_m, train.y_m))
            .collect();

        for _ in 0..120 {
            state.advance_ms(1_000);
        }
        assert!(state
            .operations
            .trains
            .iter()
            .zip(start_positions)
            .any(|(train, (x, y))| (train.x_m - x).hypot(train.y_m - y) > 50.0));
        assert!(
            state.operations.completed_trips > 0,
            "列车应实际运送并发完成乘客出行"
        );
        assert!(state.stats.completed_trips > 0);

        state.set_line_service(line_id, "8A", 64).unwrap();
        assert_eq!(state.operations.trains.len(), 64);

        state.operations.passengers.clear();
        let home_count = state
            .city
            .buildings
            .iter()
            .filter(|building| building.kind == crate::city::BuildingKind::Residential)
            .count()
            .max(1) as u32;
        let target_population = 120_000_u32;
        let base_residents = target_population / home_count;
        let remainder = target_population % home_count;
        for (index, building) in state
            .city
            .buildings
            .iter_mut()
            .filter(|building| building.kind == crate::city::BuildingKind::Residential)
            .enumerate()
        {
            building.residents = base_residents + if index == 0 { remainder } else { 0 };
        }
        state.operations.last_demand_hour = state.elapsed_ms / 1_000;
        state.advance_ms(8_000);
        assert!(
            state.operations.passengers.len() > 1_200,
            "取消乘客上限后应能同时存在超过 1200 名乘客，实际 {}",
            state.operations.passengers.len()
        );
        let snapshot = state.snapshot();
        assert!(snapshot.stats.active_passengers > 1_200);
        assert_eq!(snapshot.passengers.len(), 600);
        let passenger_json = serde_json::to_value(&snapshot.passengers[0]).unwrap();
        assert!(passenger_json.get("originBuildingId").is_none());
        assert!(passenger_json
            .get("state")
            .and_then(|state| state.get("type"))
            .is_some());

        state.remove_station(first.station_id).unwrap();
        assert!(state.infrastructure.station(first.station_id).is_none());
        assert!(state
            .infrastructure
            .edges
            .iter()
            .all(|edge| edge.from_node_id != first.node_id && edge.to_node_id != first.node_id));
        assert!(state.operations.trains.is_empty());
    }

    #[test]
    fn dynamic_snapshot_is_compact_and_static_signature_tracks_city_changes() {
        let mut state = GameState::new(77, "local", "budget", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        let dynamic = state.dynamic_snapshot();
        let full = state.snapshot();
        assert_eq!(full.version, 4);
        assert_eq!(dynamic.static_signature, full.static_signature);
        assert_eq!(dynamic.money, full.money);
        assert_eq!(dynamic.stats.population, full.stats.population);
        assert!(!state.city.buildings.is_empty());

        let before = state.static_snapshot_signature();
        state.money += 1.0;
        assert_eq!(state.static_snapshot_signature(), before);
        state.city.buildings[0].level = state.city.buildings[0].level.saturating_add(1);
        assert_ne!(state.static_snapshot_signature(), before);

        let dynamic_json = serde_json::to_value(state.dynamic_snapshot()).unwrap();
        assert!(dynamic_json.get("buildings").is_none());
        assert!(dynamic_json.get("stations").is_none());
        assert!(dynamic_json.get("trains").is_some());
        assert!(dynamic_json.get("passengers").is_some());
    }

    #[test]
    fn line_capacity_is_enforced_independently_of_platform_tracks() {
        let mut state = GameState::new(97, "local", "unlimited", "sandbox").unwrap();
        let candidate = state
            .world
            .candidates
            .iter()
            .find(|candidate| {
                state
                    .preview_station(&station_request(
                        "短站台",
                        candidate.x_m,
                        candidate.y_m,
                        StationForm::Ground,
                        "side2",
                        4,
                        1,
                    ))
                    .is_ok_and(|quote| quote.valid)
            })
            .unwrap()
            .clone();
        state.settle(candidate.id).unwrap();
        let station = state
            .build_station(&station_request(
                "短站台",
                candidate.x_m,
                candidate.y_m,
                StationForm::Ground,
                "side2",
                4,
                1,
            ))
            .unwrap();
        let line_a = state.create_line("甲线", "");
        let line_b = state.create_line("乙线", "");
        state.add_line_waypoint(line_a, station.node_id).unwrap();
        assert!(matches!(
            state.add_line_waypoint(line_b, station.node_id),
            Err(GameError::Operation(
                crate::operations::OperationError::StationLineCapacity { .. }
            ))
        ));
        assert_eq!(
            state
                .infrastructure
                .station(station.station_id)
                .unwrap()
                .assigned_lines
                .len(),
            1
        );
        state
            .upgrade_station(
                station.station_id,
                &station_request(
                    "短站台",
                    candidate.x_m,
                    candidate.y_m,
                    StationForm::Ground,
                    "twinIsland4",
                    8,
                    6,
                ),
            )
            .unwrap();
        let upgraded = state.infrastructure.station(station.station_id).unwrap();
        assert_eq!(upgraded.line_capacity, 6);
        assert_eq!(upgraded.platform_length_cars, 8);
        assert_eq!(upgraded.total_tracks, 4);
        assert_eq!(upgraded.assigned_lines.len(), 1);
    }

    #[test]
    fn monthly_settlement_applies_subsidy_and_maintenance() {
        let mut state = GameState::new(105, "local", "budget", "sandbox").unwrap();
        let candidate = state
            .world
            .candidates
            .iter()
            .find(|candidate| {
                state
                    .preview_station(&station_request(
                        "月度站",
                        candidate.x_m,
                        candidate.y_m,
                        StationForm::Ground,
                        "side2",
                        4,
                        2,
                    ))
                    .is_ok_and(|quote| quote.valid)
            })
            .unwrap()
            .clone();
        state.settle(candidate.id).unwrap();
        state
            .build_station(&station_request(
                "月度站",
                candidate.x_m,
                candidate.y_m,
                StationForm::Ground,
                "side2",
                4,
                2,
            ))
            .unwrap();
        let before_month = state.money;
        for _ in 0..72 {
            state.advance_ms(10_000);
        }
        let expected_net = state.config.economy.monthly_subsidy - state.monthly_maintenance();
        assert!((state.money - before_month - expected_net).abs() < 1.0);
        assert_eq!(state.snapshot().finance.maintenance, 30_000.0);
        assert_eq!(state.snapshot().finance.subsidy, 100_000.0);
    }

    #[test]
    fn right_angle_t_connection_override_is_accepted() {
        let config = GameConfig::load_embedded().unwrap();
        let preset = config.map_presets.get("local").unwrap();
        let world = World::generate(211, "local", preset, &config);
        let mut infrastructure = InfrastructureState::default();
        let center = (world.width_m * 0.5) as f32;
        let from =
            infrastructure.create_free_node(world.width_m * 0.5, world.width_m * 0.5, Some(0.0));
        let east = infrastructure.create_free_node(
            world.width_m * 0.5 + 800.0,
            world.width_m * 0.5,
            Some(0.0),
        );
        infrastructure.edges.push(TrackEdge {
            id: 1,
            from_node_id: from,
            to_node_id: east,
            requested_mode: StructureMode::Ground,
            resolved_mode: StructureMode::Ground,
            control1: Point::new(world.width_m * 0.5 + 260.0, world.width_m * 0.5),
            control2: Point::new(world.width_m * 0.5 + 540.0, world.width_m * 0.5),
            length_m: 800.0,
            cost: 0.0,
            pier_count: 0,
            piers: Vec::new(),
            direction: EdgeDirection::Bidirectional,
            priority: 0,
        });
        let south_heading = -std::f64::consts::FRAC_PI_2;
        let target = (0..24)
            .find_map(|step| {
                let angle = -std::f64::consts::FRAC_PI_2 + step as f64 * 0.2;
                let x = world.width_m * 0.5 + angle.cos() * 900.0;
                let y = world.width_m * 0.5 + angle.sin() * 900.0;
                let (cell_x, cell_y) = world.world_to_cell(x, y)?;
                (world.water_at(cell_x, cell_y) == WaterKind::None).then_some((x, y))
            })
            .expect("应存在相邻陆地测试点");
        let request = TrackPlanRequest {
            from_node_id: from,
            target_x_m: target.0,
            target_y_m: target.1,
            target_node_id: None,
            requested_mode: StructureMode::Auto,
            start_heading_override_rad: Some(south_heading),
            end_heading_override_rad: None,
        };
        let plan = infrastructure.plan_track(&world, &config, &request);
        assert!((plan.start_heading_rad - south_heading).abs() < 1e-6);
        assert!(
            !plan
                .reason
                .as_deref()
                .is_some_and(|reason| reason.contains("T 形换乘")),
            "应允许 90° T 形接入"
        );
        let _ = center;
    }
}

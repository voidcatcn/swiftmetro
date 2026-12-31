use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::city::{BlockedArea, Building, CityGrowthReport, CityState, CitySummary, GrowthAnchor};
use crate::config::{ConfigError, GameConfig, GoalPreset, MapPreset};
use crate::infrastructure::{
    sample_control_curve, InfrastructureState, Point, Station, StationForm, StationPlanRequest,
    StructureMode, TrackEdge, TrackNode, TrackPlanRequest,
};
use crate::world::SiteCandidate;
use crate::world::World;

pub const FIXED_STEP_MS: u64 = 250;
pub const GAME_DAY_MS: u64 = 24_000;
pub const GAME_MONTH_DAYS: u64 = 30;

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
    #[error("当前节点已有两条以上轨道，不能再单独调整方向")]
    NodeHeadingLocked,
    #[error("方向角无效")]
    InvalidHeading,
    #[error("工程不可施工：{0}")]
    InvalidConstruction(String),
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
pub struct SurveySummary {
    pub surveyed_cells: usize,
    pub total_cells: usize,
    pub coverage: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSnapshot {
    pub version: u32,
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
    pub candidates: Vec<SiteCandidate>,
    pub survey: SurveySummary,
    pub stats: GameStats,
    pub buildings: Vec<Building>,
    pub stations: Vec<Station>,
    pub track_nodes: Vec<TrackNode>,
    pub track_edges: Vec<TrackEdge>,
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
    pub budget_mode: BudgetMode,
    pub goal_key: String,
    pub money: f64,
    pub elapsed_ms: u64,
    pub accumulator_ms: u64,
    pub settlement: Option<SettlementState>,
    pub stats: GameStats,
    pub last_finance_month: u64,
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
            budget_mode,
            goal_key: goal_key.to_owned(),
            money: starting_budget,
            elapsed_ms: 0,
            accumulator_ms: 0,
            settlement: None,
            stats: GameStats::default(),
            last_finance_month: 0,
            revision: 1,
            last_event: Some("地图生成完成，请选择初始聚落".to_owned()),
        })
    }

    pub fn snapshot(&self) -> GameSnapshot {
        let goal = self.goal_snapshot();
        let surveyed_cells = self.world.surveyed_cells();
        let total_cells = self.world.len();
        let elapsed_minutes = self.elapsed_ms / 1_000;
        let game_hour = (elapsed_minutes % 24) as u32;
        let game_day = elapsed_minutes / 24;
        GameSnapshot {
            version: 2,
            seed: self.seed,
            map_key: self.map_key.clone(),
            map_label: self.map_preset.label.clone(),
            width_meters: self.map_preset.width_meters,
            grid_size: self.map_preset.grid_size,
            cell_meters: self.map_preset.cell_meters,
            budget_mode: self.budget_mode,
            funds_unlimited: self.budget_mode == BudgetMode::Unlimited,
            money: self.money,
            goal,
            time_ms: self.elapsed_ms,
            game_hour,
            game_day,
            game_month: game_day / GAME_MONTH_DAYS,
            settlement: self.settlement.clone(),
            candidates: self.world.candidates.clone(),
            survey: SurveySummary {
                surveyed_cells,
                total_cells,
                coverage: surveyed_cells as f64 / total_cells.max(1) as f64,
            },
            stats: self.stats.clone(),
            buildings: self.city.buildings.clone(),
            stations: self.infrastructure.stations.clone(),
            track_nodes: self.infrastructure.nodes.clone(),
            track_edges: self.infrastructure.edges.clone(),
            revision: self.revision,
            last_event: self.last_event.clone(),
        }
    }

    pub fn snapshot_json(&self) -> String {
        serde_json::to_string(&self.snapshot()).expect("快照必须可序列化")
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
        self.city =
            CityState::initialize(&self.world, candidate.x_m, candidate.y_m, self.seed, day);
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
        self.last_event = Some(format!("完成区域地质探测，新揭示 {revealed} 个网格"));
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
        if self.infrastructure.node_degree(node_id) > 1 {
            return Err(GameError::NodeHeadingLocked);
        }
        let radians = heading_degrees.to_radians();
        self.infrastructure.set_node_heading(node_id, radians);
        self.last_event = Some(format!("轨道节点 {node_id} 方向已调整"));
        self.revision = self.revision.wrapping_add(1);
        Ok(())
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
            if self.budget_mode == BudgetMode::Budget {
                let subsidy = self.config.economy.monthly_subsidy;
                self.money += subsidy;
                self.last_event = Some(format!(
                    "第 {} 月结算：城市补贴 ¥{:.2}M 已到账",
                    game_month,
                    subsidy / 1_000_000.0
                ));
                self.revision = self.revision.wrapping_add(1);
            }
        }
        if game_day > self.city.last_growth_day {
            self.growth_step(game_day);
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
                    + station.assigned_lines.len() as f64 * 0.10,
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
                let completed = match objective.comparison.as_str() {
                    "atMost" => current <= objective.target,
                    _ => current >= objective.target,
                };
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

    fn objective_value(&self, kind: &str) -> f64 {
        match kind {
            "servedPopulation" => self.stats.population as f64,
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

    fn sync_stats(&mut self) {
        let summary: CitySummary = self.city.summary();
        self.stats.population = summary.population;
        self.stats.jobs = summary.jobs;
        self.stats.buildings = summary.buildings;
        self.stats.hospital_coverage = summary.hospital_coverage;
        self.stats.stations = self.infrastructure.stations.len() as u32;
        self.stats.track_edges = self.infrastructure.edges.len() as u32;
        self.stats.track_nodes = self.infrastructure.nodes.len() as u32;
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
        assert!(state.city.buildings.len() >= 20);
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
}

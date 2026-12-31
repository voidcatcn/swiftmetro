use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::{ConfigError, GameConfig, GoalPreset, MapPreset};
use crate::world::{SiteCandidate, World};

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
    pub revision: u64,
    pub last_event: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveySummary {
    pub surveyed_cells: usize,
    pub total_cells: usize,
    pub coverage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub config: GameConfig,
    pub seed: u64,
    pub map_key: String,
    pub map_preset: MapPreset,
    pub world: World,
    pub budget_mode: BudgetMode,
    pub goal_key: String,
    pub money: f64,
    pub elapsed_ms: u64,
    pub accumulator_ms: u64,
    pub settlement: Option<SettlementState>,
    pub stats: GameStats,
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
            budget_mode,
            goal_key: goal_key.to_owned(),
            money: starting_budget,
            elapsed_ms: 0,
            accumulator_ms: 0,
            settlement: None,
            stats: GameStats::default(),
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
            version: 1,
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
            return Err(GameError::SettlementAlreadyExists);
        }
        let candidate = self
            .world
            .settle(site_id)
            .map_err(|_| GameError::InvalidSite)?
            .clone();
        let day = self.elapsed_ms / GAME_DAY_MS;
        self.settlement = Some(SettlementState {
            site_id,
            label: candidate.label.clone(),
            x_m: candidate.x_m,
            y_m: candidate.y_m,
            founded_day: day,
        });
        self.last_event = Some(format!("{} 初始聚落建立完成", candidate.label));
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
        let affordable = self.budget_mode == BudgetMode::Unlimited || cost <= self.money;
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
        if self.budget_mode == BudgetMode::Budget && quote.cost > self.money {
            return Err(GameError::InsufficientFunds {
                required: quote.cost,
                available: self.money,
            });
        }
        if self.budget_mode == BudgetMode::Budget {
            self.money = (self.money - quote.cost).max(0.0);
        }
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
        // Stage 2+ extend this deterministic fixed step with city growth and operations.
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_snapshot_for_both_map_presets() {
        let local = GameState::new(1, "local", "budget", "sandbox").unwrap();
        assert_eq!(local.snapshot().grid_size, 512);
        let metro = GameState::new(1, "metro", "unlimited", "sandbox").unwrap();
        assert_eq!(metro.snapshot().grid_size, 1024);
        assert!(metro.snapshot().funds_unlimited);
    }

    #[test]
    fn settlement_can_only_be_chosen_once() {
        let mut state = GameState::new(11, "local", "budget", "sandbox").unwrap();
        let first = state.world.candidates[0].id;
        state.settle(first).unwrap();
        assert!(state.snapshot().settlement.is_some());
        assert!(matches!(
            state.settle(first.wrapping_add(999)),
            Err(GameError::SettlementAlreadyExists)
        ));
    }

    #[test]
    fn survey_deducts_money_and_is_idempotent() {
        let mut state = GameState::new(17, "local", "budget", "sandbox").unwrap();
        let before = state.money;
        let outcome = state.survey_circle(6400.0, 6400.0, 800.0).unwrap();
        assert!(outcome.cost > 0.0);
        assert_eq!(state.money, before - outcome.cost);
        assert!(matches!(
            state.survey_circle(6400.0, 6400.0, 800.0),
            Err(GameError::NoNewSurveyData)
        ));
    }

    #[test]
    fn unlimited_mode_does_not_deduct_survey_cost() {
        let mut state = GameState::new(17, "local", "unlimited", "sandbox").unwrap();
        let before = state.money;
        let outcome = state.survey_circle(6400.0, 6400.0, 800.0).unwrap();
        assert!(outcome.cost > 0.0);
        assert_eq!(state.money, before);
    }

    #[test]
    fn advance_is_fixed_step_and_scales_by_input_only() {
        let mut state = GameState::new(5, "local", "budget", "sandbox").unwrap();
        assert!(!state.advance_ms(249));
        assert_eq!(state.elapsed_ms, 0);
        assert!(state.advance_ms(1));
        assert_eq!(state.elapsed_ms, 250);
        state.advance_ms(2_000);
        assert_eq!(state.elapsed_ms, 2_250);
    }
}

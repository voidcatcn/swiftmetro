pub mod config;
pub mod noise;
pub mod rng;
pub mod state;
pub mod world;

pub use config::{GameConfig, MapPreset};
pub use state::{
    BudgetMode, GameError, GameSnapshot, GameState, GameStats, GoalSnapshot, ObjectiveProgress,
    SettlementState, SurveyOutcome, SurveyQuote, SurveySummary, GAME_DAY_MS, GAME_MONTH_DAYS,
};
pub use world::{SiteCandidate, SurfaceKind, WaterKind, World};

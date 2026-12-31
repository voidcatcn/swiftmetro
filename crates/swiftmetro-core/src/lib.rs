pub mod city;
pub mod config;
pub mod infrastructure;
pub mod noise;
pub mod rng;
pub mod state;
pub mod world;

pub use city::{BlockedArea, Building, BuildingKind, CityState};
pub use config::{GameConfig, MapPreset};
pub use infrastructure::{
    InfrastructureState, LinePlatformAssignment, Point, Station, StationForm, StationPlanRequest,
    StructureMode, TrackEdge, TrackNode, TrackPlanRequest,
};
pub use state::{
    BudgetMode, GameError, GameSnapshot, GameState, GameStats, GoalSnapshot, ObjectiveProgress,
    SettlementState, StationOutcome, StationQuote, SurveyOutcome, SurveyQuote, SurveySummary,
    TrackOutcome, TrackQuote, GAME_DAY_MS, GAME_MONTH_DAYS,
};
pub use world::{SiteCandidate, SurfaceKind, WaterKind, World};

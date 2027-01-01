pub mod city;
pub mod config;
pub mod infrastructure;
pub mod noise;
pub mod operations;
pub mod rng;
pub mod savegame;
pub mod state;
pub mod world;

pub use city::{BlockedArea, Building, BuildingKind, CityState};
pub use config::{GameConfig, MapPreset};
pub use infrastructure::{
    EdgeDirection, InfrastructureState, LinePlatformAssignment, Point, Station, StationForm,
    StationPlanRequest, StructureMode, TrackEdge, TrackNode, TrackPlanRequest,
};
pub use state::{
    BudgetMode, CandidateSnapshot, DemolitionOutcome, DynamicGameSnapshot, GameError, GameSnapshot,
    GameState, GameStats, GoalSnapshot, ObjectiveProgress, SettlementState, StationOutcome,
    StationQuote, SurveyOutcome, SurveyQuote, SurveySummary, TrackOutcome, TrackQuote,
    TrainSnapshot, GAME_DAY_MS, GAME_MONTH_DAYS,
};
pub use world::{SiteCandidate, SurfaceKind, WaterKind, World};

pub use operations::{
    LineMutationOutcome, OperationError, OperationReport, OperationsState, Passenger,
    PassengerSnapshot, PassengerState, PassengerStateSnapshot, ServicePlan, Train,
    TrainComposition, TrainType, TransitLine, TripLeg,
};

pub use savegame::{decode_game, encode_game, SaveError, SAVE_FORMAT_VERSION};

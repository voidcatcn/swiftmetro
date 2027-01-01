use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::city::CityState;
use crate::config::{GameConfig, MapPreset};
use crate::infrastructure::InfrastructureState;
use crate::operations::OperationsState;
use crate::state::{BudgetMode, GameState, GameStats, SettlementState};
use crate::world::{SiteCandidate, World, STRATA_LAYERS};

pub const SAVE_FORMAT_VERSION: u32 = 1;
const SAVE_MAGIC: &[u8; 8] = b"SWMTR001";

#[derive(Debug, Error)]
pub enum SaveError {
    #[error("存档编码失败：{0}")]
    Encode(String),
    #[error("存档解码失败：{0}")]
    Decode(String),
    #[error("这不是 SwiftMetro 存档文件")]
    InvalidMagic,
    #[error("存档版本过短或已损坏")]
    Truncated,
    #[error("不支持的存档版本：{0}，当前支持 {SAVE_FORMAT_VERSION}")]
    UnsupportedVersion(u32),
}

#[derive(Serialize)]
struct SavePayload<'a> {
    state: &'a GameState,
}

#[derive(Deserialize)]
struct OwnedSavePayload {
    state: GameState,
}

/// 中间版本曾把 `SiteCandidate.estimated_population` 直接写进 bincode。
/// 当前人口由 `score` 派生，但读取旧存档时需要按旧字段顺序跳过这个占位字段。
#[derive(Deserialize)]
struct LegacyOwnedSavePayload {
    state: LegacyGameState,
}

#[derive(Deserialize)]
struct LegacyGameState {
    config: GameConfig,
    seed: u64,
    map_key: String,
    map_preset: MapPreset,
    world: LegacyWorld,
    city: CityState,
    infrastructure: InfrastructureState,
    operations: OperationsState,
    budget_mode: BudgetMode,
    goal_key: String,
    money: f64,
    elapsed_ms: u64,
    accumulator_ms: u64,
    settlement: Option<SettlementState>,
    stats: GameStats,
    last_finance_month: u64,
    revision: u64,
    last_event: Option<String>,
}

#[derive(Deserialize)]
struct LegacyWorld {
    seed: u64,
    map_key: String,
    width_m: f64,
    grid_size: u32,
    cell_m: f64,
    sea_level: f32,
    lake_level: f32,
    height: Vec<u16>,
    water: Vec<u8>,
    surface: Vec<u8>,
    strata: Vec<[u8; STRATA_LAYERS]>,
    strata_stability: Vec<u8>,
    strata_water_risk: Vec<u8>,
    tunnel_layer: Vec<u8>,
    foundation_layer: Vec<u8>,
    surveyed: Vec<u8>,
    candidates: Vec<LegacySiteCandidate>,
    settled_site: Option<u32>,
}

#[derive(Deserialize)]
struct LegacySiteCandidate {
    id: u32,
    x_m: f64,
    y_m: f64,
    score: f32,
    #[allow(dead_code)]
    estimated_population: u32,
    label: String,
}

impl From<LegacySiteCandidate> for SiteCandidate {
    fn from(candidate: LegacySiteCandidate) -> Self {
        Self {
            id: candidate.id,
            x_m: candidate.x_m,
            y_m: candidate.y_m,
            score: candidate.score,
            label: candidate.label,
        }
    }
}

impl From<LegacyWorld> for World {
    fn from(world: LegacyWorld) -> Self {
        Self {
            seed: world.seed,
            map_key: world.map_key,
            width_m: world.width_m,
            grid_size: world.grid_size,
            cell_m: world.cell_m,
            sea_level: world.sea_level,
            lake_level: world.lake_level,
            height: world.height,
            water: world.water,
            surface: world.surface,
            strata: world.strata,
            strata_stability: world.strata_stability,
            strata_water_risk: world.strata_water_risk,
            tunnel_layer: world.tunnel_layer,
            foundation_layer: world.foundation_layer,
            surveyed: world.surveyed,
            candidates: world.candidates.into_iter().map(Into::into).collect(),
            settled_site: world.settled_site,
            surveyed_count: 0,
        }
    }
}

impl From<LegacyGameState> for GameState {
    fn from(state: LegacyGameState) -> Self {
        Self {
            config: state.config,
            seed: state.seed,
            map_key: state.map_key,
            map_preset: state.map_preset,
            world: state.world.into(),
            city: state.city,
            infrastructure: state.infrastructure,
            operations: state.operations,
            budget_mode: state.budget_mode,
            goal_key: state.goal_key,
            money: state.money,
            elapsed_ms: state.elapsed_ms,
            accumulator_ms: state.accumulator_ms,
            settlement: state.settlement,
            stats: state.stats,
            last_finance_month: state.last_finance_month,
            month_fare_revenue: 0.0,
            month_completed_trips: 0,
            revision: state.revision,
            last_event: state.last_event,
        }
    }
}

pub fn encode_game(state: &GameState) -> Result<Vec<u8>, SaveError> {
    let payload = bincode::serialize(&SavePayload { state })
        .map_err(|error| SaveError::Encode(error.to_string()))?;
    let mut bytes = Vec::with_capacity(12 + payload.len());
    bytes.extend_from_slice(SAVE_MAGIC);
    bytes.extend_from_slice(&SAVE_FORMAT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}

pub fn decode_game(bytes: &[u8]) -> Result<GameState, SaveError> {
    if bytes.len() < 12 {
        return Err(SaveError::Truncated);
    }
    if &bytes[..8] != SAVE_MAGIC {
        return Err(SaveError::InvalidMagic);
    }
    let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if version != SAVE_FORMAT_VERSION {
        return Err(SaveError::UnsupportedVersion(version));
    }
    let payload_bytes = &bytes[12..];
    let state = match bincode::deserialize::<OwnedSavePayload>(payload_bytes) {
        Ok(payload) => payload.state,
        Err(current_error) => {
            let legacy = bincode::deserialize::<LegacyOwnedSavePayload>(payload_bytes)
                .map_err(|_| SaveError::Decode(current_error.to_string()))?;
            GameState::from(legacy.state)
        }
    };
    finalize_state(state)
}

fn finalize_state(mut state: GameState) -> Result<GameState, SaveError> {
    let live_config = GameConfig::load_embedded()
        .map_err(|error| SaveError::Decode(format!("无法读取当前经济规则：{error}")))?;
    state.config.economy = live_config.economy;
    state.world.refresh_surveyed_count();
    state.operations.ensure_unique_line_colours();
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::estimate_settlement_population;

    #[test]
    fn rejects_foreign_or_future_files() {
        assert!(matches!(decode_game(b"short"), Err(SaveError::Truncated)));
        let mut bytes = vec![0_u8; 16];
        assert!(matches!(decode_game(&bytes), Err(SaveError::InvalidMagic)));
        bytes[..8].copy_from_slice(SAVE_MAGIC);
        bytes[8..12].copy_from_slice(&99_u32.to_le_bytes());
        assert!(matches!(
            decode_game(&bytes),
            Err(SaveError::UnsupportedVersion(99))
        ));
    }

    #[derive(Serialize)]
    struct LegacyPayload<'a> {
        state: LegacyState<'a>,
    }

    #[derive(Serialize)]
    struct LegacyState<'a> {
        config: &'a GameConfig,
        seed: u64,
        map_key: &'a str,
        map_preset: &'a MapPreset,
        world: &'a LegacyTestWorld,
        city: &'a CityState,
        infrastructure: &'a InfrastructureState,
        operations: &'a OperationsState,
        budget_mode: BudgetMode,
        goal_key: &'a str,
        money: f64,
        elapsed_ms: u64,
        accumulator_ms: u64,
        settlement: Option<&'a SettlementState>,
        stats: &'a GameStats,
        last_finance_month: u64,
        revision: u64,
        last_event: Option<&'a str>,
    }

    #[derive(Serialize)]
    struct LegacyTestWorld {
        seed: u64,
        map_key: String,
        width_m: f64,
        grid_size: u32,
        cell_m: f64,
        sea_level: f32,
        lake_level: f32,
        height: Vec<u16>,
        water: Vec<u8>,
        surface: Vec<u8>,
        strata: Vec<[u8; STRATA_LAYERS]>,
        strata_stability: Vec<u8>,
        strata_water_risk: Vec<u8>,
        tunnel_layer: Vec<u8>,
        foundation_layer: Vec<u8>,
        surveyed: Vec<u8>,
        candidates: Vec<LegacyTestCandidate>,
        settled_site: Option<u32>,
    }

    #[derive(Serialize)]
    struct LegacyTestCandidate {
        id: u32,
        x_m: f64,
        y_m: f64,
        score: f32,
        estimated_population: u32,
        label: String,
    }

    fn legacy_test_world(world: &World) -> LegacyTestWorld {
        LegacyTestWorld {
            seed: world.seed,
            map_key: world.map_key.clone(),
            width_m: world.width_m,
            grid_size: world.grid_size,
            cell_m: world.cell_m,
            sea_level: world.sea_level,
            lake_level: world.lake_level,
            height: world.height.clone(),
            water: world.water.clone(),
            surface: world.surface.clone(),
            strata: world.strata.clone(),
            strata_stability: world.strata_stability.clone(),
            strata_water_risk: world.strata_water_risk.clone(),
            tunnel_layer: world.tunnel_layer.clone(),
            foundation_layer: world.foundation_layer.clone(),
            surveyed: world.surveyed.clone(),
            candidates: world
                .candidates
                .iter()
                .map(|candidate| LegacyTestCandidate {
                    id: candidate.id,
                    x_m: candidate.x_m,
                    y_m: candidate.y_m,
                    score: candidate.score,
                    estimated_population: estimate_settlement_population(candidate.score),
                    label: candidate.label.clone(),
                })
                .collect(),
            settled_site: world.settled_site,
        }
    }

    #[test]
    fn legacy_v1_candidate_population_layout_loads() {
        let mut state = GameState::new(321, "local", "budget", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        state.config.economy.fare = 4.0;
        state.config.economy.monthly_subsidy = 1_200_000.0;
        let legacy_world = legacy_test_world(&state.world);
        let legacy = LegacyPayload {
            state: LegacyState {
                config: &state.config,
                seed: state.seed,
                map_key: &state.map_key,
                map_preset: &state.map_preset,
                world: &legacy_world,
                city: &state.city,
                infrastructure: &state.infrastructure,
                operations: &state.operations,
                budget_mode: state.budget_mode,
                goal_key: &state.goal_key,
                money: state.money,
                elapsed_ms: state.elapsed_ms,
                accumulator_ms: state.accumulator_ms,
                settlement: state.settlement.as_ref(),
                stats: &state.stats,
                last_finance_month: state.last_finance_month,
                revision: state.revision,
                last_event: state.last_event.as_deref(),
            },
        };
        let payload = bincode::serialize(&legacy).unwrap();
        let mut bytes = Vec::with_capacity(12 + payload.len());
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);
        let restored = decode_game(&bytes).unwrap();
        assert_eq!(restored.seed, 321);
        assert_eq!(restored.city.buildings.len(), state.city.buildings.len());
        assert_eq!(
            restored.settlement.map(|site| site.site_id),
            Some(candidate.id)
        );
        assert_eq!(
            restored.world.candidates.len(),
            state.world.candidates.len()
        );
        assert_eq!(
            restored.world.candidates[0].label,
            state.world.candidates[0].label
        );
        assert_eq!(restored.config.economy.fare, 8.0);
        assert_eq!(restored.config.economy.monthly_subsidy, 100_000.0);
    }

    #[test]
    fn save_roundtrip_preserves_active_passengers() {
        let mut state = GameState::new(456, "local", "budget", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        state
            .operations
            .passengers
            .push(crate::operations::Passenger {
                id: 77,
                origin_building_id: 1,
                destination_building_id: 2,
                origin_x_m: 100.0,
                origin_y_m: 200.0,
                destination_x_m: 300.0,
                destination_y_m: 400.0,
                x_m: 100.0,
                y_m: 200.0,
                plan: Vec::new(),
                leg_index: 0,
                final_station_id: 0,
                destination_walk_s: 0.0,
                state: crate::operations::PassengerState::Waiting { station_id: 5 },
                waiting_s: 12.5,
            });
        state.revision += 1;
        let json = serde_json::to_value(&state.operations.passengers[0].state).unwrap();
        assert_eq!(json["type"], "waiting");
        let bytes = encode_game(&state).unwrap();
        let restored = decode_game(&bytes).unwrap();
        assert_eq!(restored.operations.passengers.len(), 1);
        let passenger = &restored.operations.passengers[0];
        assert_eq!(passenger.id, 77);
        assert_eq!(passenger.waiting_s, 12.5);
        assert!(matches!(
            passenger.state,
            crate::operations::PassengerState::Waiting { station_id: 5 }
        ));
    }

    #[test]
    fn save_roundtrip_preserves_world_and_construction() {
        let mut state = GameState::new(123, "local", "budget", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        state
            .survey_circle(candidate.x_m, candidate.y_m, 600.0)
            .unwrap();
        state.config.economy.fare = 4.0;
        state.config.economy.monthly_subsidy = 1_200_000.0;
        let bytes = encode_game(&state).unwrap();
        let restored = decode_game(&bytes).unwrap();
        assert_eq!(restored.seed, state.seed);
        assert_eq!(restored.world.height, state.world.height);
        assert_eq!(restored.world.water, state.world.water);
        assert_eq!(restored.city.buildings.len(), state.city.buildings.len());
        assert_eq!(
            restored.snapshot().stats.population,
            state.snapshot().stats.population
        );
        assert_eq!(restored.config.economy.fare, 8.0);
        assert_eq!(restored.config.economy.monthly_subsidy, 100_000.0);
    }
}

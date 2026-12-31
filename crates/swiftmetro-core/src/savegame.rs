use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::GameConfig;
use crate::state::GameState;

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
    let payload: OwnedSavePayload =
        bincode::deserialize(&bytes[12..]).map_err(|error| SaveError::Decode(error.to_string()))?;
    let mut state = payload.state;
    let live_config = GameConfig::load_embedded()
        .map_err(|error| SaveError::Decode(format!("无法读取当前经济规则：{error}")))?;
    state.config.economy = live_config.economy;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        map_preset: &'a crate::config::MapPreset,
        world: &'a crate::world::World,
        city: &'a crate::city::CityState,
        infrastructure: &'a crate::infrastructure::InfrastructureState,
        operations: &'a crate::operations::OperationsState,
        budget_mode: crate::state::BudgetMode,
        goal_key: &'a str,
        money: f64,
        elapsed_ms: u64,
        accumulator_ms: u64,
        settlement: Option<&'a crate::state::SettlementState>,
        stats: &'a crate::state::GameStats,
        last_finance_month: u64,
        revision: u64,
        last_event: Option<&'a str>,
    }

    #[test]
    fn legacy_v1_layout_without_derived_candidate_field_loads() {
        let mut state = GameState::new(321, "local", "budget", "sandbox").unwrap();
        let candidate = state.world.candidates[0].clone();
        state.settle(candidate.id).unwrap();
        state.config.economy.fare = 4.0;
        state.config.economy.monthly_subsidy = 1_200_000.0;
        let legacy = LegacyPayload {
            state: LegacyState {
                config: &state.config,
                seed: state.seed,
                map_key: &state.map_key,
                map_preset: &state.map_preset,
                world: &state.world,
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
        assert_eq!(restored.config.economy.fare, 8.0);
        assert_eq!(restored.config.economy.monthly_subsidy, 100_000.0);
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

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const EMBEDDED_CONFIG: &str = include_str!("../../../data/game.rules.json");

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("规则文件不是有效 JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("规则校验失败: {0}")]
    Validation(String),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameConfig {
    pub schema_version: u32,
    pub map_presets: BTreeMap<String, MapPreset>,
    pub geology: GeologyConfig,
    pub survey: SurveyConfig,
    pub economy: EconomyConfig,
    pub construction: ConstructionConfig,
    pub station_templates: BTreeMap<String, StationTemplateSpec>,
    pub trains: BTreeMap<String, TrainSpec>,
    pub goals: BTreeMap<String, GoalPreset>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapPreset {
    pub label: String,
    pub width_meters: f64,
    pub grid_size: u32,
    pub cell_meters: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeologyConfig {
    pub sea_level: f32,
    pub lake_level: f32,
    pub river_accumulation_base: u32,
    pub min_tunnel_stability: f32,
    pub max_tunnel_water: f32,
    pub rocks: Vec<RockSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RockSpec {
    pub id: String,
    pub name: String,
    pub color: String,
    pub hardness: f32,
    pub base_stability: f32,
    pub permeability: f32,
    pub cave_risk: f32,
    pub tunnelable: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyConfig {
    pub base_cost: f64,
    pub cost_per_square_kilometre: f64,
    pub min_radius_meters: f64,
    pub max_radius_meters: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyConfig {
    pub starting_budget: f64,
    pub fare: f64,
    pub monthly_subsidy: f64,
    pub survey_cost_multiplier: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConstructionConfig {
    pub track_half_width_m: f64,
    pub elevated_clearance_m: f64,
    pub pier_spacing_m: f64,
    pub pier_search_radius_m: f64,
    pub demolition_compensation_multiplier: f64,
    pub ground_cost_per_km: f64,
    pub tunnel_cost_per_km: f64,
    pub elevated_cost_per_km: f64,
    pub bridge_cost_per_km: f64,
    pub node_cost: f64,
    pub station_base_cost: f64,
    pub platform_car_cost: f64,
    pub line_capacity_unit_cost: f64,
    pub ground_earthwork_multiplier: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StationTemplateSpec {
    pub label: String,
    pub tracks: u8,
    pub groups: Vec<PlatformGroupSpec>,
    pub cost_multiplier: f64,
    #[serde(default)]
    pub terminal: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformGroupSpec {
    pub id: u8,
    pub kind: String,
    pub level: u8,
    pub tracks: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainSpec {
    pub label: String,
    pub width_meters: f32,
    pub capacity_per_car: u32,
    pub speed_meters_per_second: f32,
    pub cost_per_car: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalPreset {
    pub label: String,
    pub objectives: Vec<GoalObjective>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalObjective {
    #[serde(rename = "type")]
    pub kind: String,
    pub target: f64,
    #[serde(default = "default_comparison")]
    pub comparison: String,
}

fn default_comparison() -> String {
    "atLeast".to_owned()
}

impl GameConfig {
    pub fn load_embedded() -> Result<Self, ConfigError> {
        let config: Self = serde_json::from_str(EMBEDDED_CONFIG)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.schema_version != 1 {
            return Err(ConfigError::Validation(format!(
                "不支持 schemaVersion={}，当前只支持 1",
                self.schema_version
            )));
        }
        if self.map_presets.is_empty() {
            return Err(ConfigError::Validation("没有地图预设".to_owned()));
        }
        for (key, preset) in &self.map_presets {
            let expected_width = preset.grid_size as f64 * preset.cell_meters;
            if (expected_width - preset.width_meters).abs() > 1e-6 {
                return Err(ConfigError::Validation(format!(
                    "地图 {key} 的 widthMeters 与 gridSize × cellMeters 不一致"
                )));
            }
        }
        if self.geology.rocks.len() < 3 {
            return Err(ConfigError::Validation("岩石种类过少".to_owned()));
        }
        for rock in &self.geology.rocks {
            parse_hex_color(&rock.color).map_err(|message| {
                ConfigError::Validation(format!("岩石 {} 颜色无效: {message}", rock.id))
            })?;
        }
        if !self.goals.contains_key("sandbox") {
            return Err(ConfigError::Validation("缺少 sandbox 目标预设".to_owned()));
        }
        let c = &self.construction;
        if c.ground_cost_per_km <= 0.0
            || c.tunnel_cost_per_km <= 0.0
            || c.elevated_cost_per_km <= 0.0
            || c.bridge_cost_per_km <= 0.0
            || c.station_base_cost <= 0.0
            || c.pier_spacing_m <= 0.0
        {
            return Err(ConfigError::Validation(
                "建设成本与桥墩间距必须大于 0".to_owned(),
            ));
        }
        if self.station_templates.is_empty() {
            return Err(ConfigError::Validation("没有车站模板".to_owned()));
        }
        for (key, template) in &self.station_templates {
            if template.tracks == 0 || template.groups.is_empty() || template.cost_multiplier <= 0.0
            {
                return Err(ConfigError::Validation(format!("车站模板 {key} 配置无效")));
            }
            let mut seen_tracks = vec![false; template.tracks as usize];
            for group in &template.groups {
                if !matches!(group.kind.as_str(), "side" | "island") {
                    return Err(ConfigError::Validation(format!(
                        "车站模板 {key} 的平台类型 {} 无效",
                        group.kind
                    )));
                }
                for &track in &group.tracks {
                    let index = track as usize;
                    if index >= seen_tracks.len() || seen_tracks[index] {
                        return Err(ConfigError::Validation(format!(
                            "车站模板 {key} 的股道 {track} 重复或越界"
                        )));
                    }
                    seen_tracks[index] = true;
                }
            }
            if seen_tracks.iter().any(|seen| !seen) {
                return Err(ConfigError::Validation(format!(
                    "车站模板 {key} 存在未分配的股道"
                )));
            }
        }
        Ok(())
    }

    pub fn rock_index(&self, id: &str) -> Option<usize> {
        self.geology.rocks.iter().position(|rock| rock.id == id)
    }
}

pub fn parse_hex_color(value: &str) -> Result<[u8; 3], String> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    if hex.len() != 6 {
        return Err("必须是 #RRGGBB".to_owned());
    }
    let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| "红色通道无效".to_owned())?;
    let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| "绿色通道无效".to_owned())?;
    let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| "蓝色通道无效".to_owned())?;
    Ok([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_rules_are_valid() {
        let config = GameConfig::load_embedded().expect("规则文件应有效");
        assert!(config.map_presets.contains_key("local"));
        assert!(config.map_presets.contains_key("metro"));
        assert!(config.rock_index("granite").is_some());
    }

    #[test]
    fn parses_hex_colours() {
        assert_eq!(parse_hex_color("#0aB1ff").unwrap(), [10, 177, 255]);
        assert!(parse_hex_color("blue").is_err());
    }
}

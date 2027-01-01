use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::city::{Building, BuildingKind, CityState};
use crate::config::GameConfig;
use crate::infrastructure::{
    cubic_derivatives, cubic_point, EdgeDirection, InfrastructureState, LinePlatformAssignment,
    Station, TrackEdge,
};
use crate::rng::Rng;
use crate::world::{SurfaceKind, WaterKind, World};

const WALK_SPEED_MPS: f64 = 30.0;
const MAX_WALK_RADIUS_M: f64 = 2_400.0;
const TRAIN_ACCELERATION_MPS2: f64 = 1.45;
const STOP_DWELL_BASE_S: f64 = 2.8;
const STOP_DWELL_PER_PASSENGER_S: f64 = 0.045;
const MAX_RENDERED_PASSENGERS: usize = 600;
const MAX_DEMAND_BATCH_PER_STEP: usize = 64;
const DEMAND_STATION_SHORTLIST: usize = 8;
const DEMAND_ROUTED_STATIONS: usize = 3;
const LINE_PALETTE_SIZE: u32 = 128;
const LINE_FAMILIES: [(f64, f64, f64); 8] = [
    (0.022_222_222, 0.42, 0.52),
    (0.100_000_000, 0.44, 0.50),
    (0.480_555_556, 0.32, 0.44),
    (0.586_111_111, 0.32, 0.49),
    (0.752_777_778, 0.26, 0.52),
    (0.944_444_444, 0.34, 0.55),
    (0.269_444_444, 0.26, 0.45),
    (0.538_888_889, 0.22, 0.45),
];
const LINE_LIGHT_DELTAS: [f64; 16] = [
    0.0, -0.07, 0.07, -0.12, 0.12, -0.04, 0.04, -0.10, 0.10, -0.02, 0.02, 0.08, -0.08, 0.14, -0.14,
    0.05,
];
const LINE_SAT_SCALES: [f64; 16] = [
    1.0, 0.80, 0.80, 0.65, 0.65, 1.10, 1.10, 0.90, 0.90, 0.72, 0.72, 0.60, 0.60, 0.55, 0.55, 0.85,
];
const LINE_HUE_SHIFTS: [f64; 16] = [
    0.0, -3.0, 3.0, -2.0, 2.0, -4.0, 4.0, -1.0, 1.0, -3.0, 3.0, -2.0, 2.0, -4.0, 4.0, 0.0,
];
const LINE_EXTRA_SATURATIONS: [f64; 4] = [0.22, 0.28, 0.20, 0.26];
const LINE_EXTRA_LIGHTNESSES: [f64; 4] = [0.42, 0.50, 0.37, 0.46];

fn line_palette_colour(index: u32) -> String {
    if index >= LINE_PALETTE_SIZE {
        let extra = index - LINE_PALETTE_SIZE;
        let hue = ((extra as f64 * 137.507_764 + 18.0).rem_euclid(360.0)) / 360.0;
        let slot = extra as usize % LINE_EXTRA_SATURATIONS.len();
        let (r, g, b) = hsl_to_rgb(
            hue,
            LINE_EXTRA_SATURATIONS[slot],
            LINE_EXTRA_LIGHTNESSES[slot],
        );
        return format!("#{r:02x}{g:02x}{b:02x}");
    }
    let family = index as usize % LINE_FAMILIES.len();
    let variant = (index as usize / LINE_FAMILIES.len()).min(LINE_LIGHT_DELTAS.len() - 1);
    let (hue, saturation, lightness) = LINE_FAMILIES[family];
    let adjusted_lightness = (lightness + LINE_LIGHT_DELTAS[variant]).clamp(0.34, 0.65);
    let adjusted_saturation = (saturation * LINE_SAT_SCALES[variant]).clamp(0.12, 0.46);
    let adjusted_hue = (hue + LINE_HUE_SHIFTS[variant] / 360.0).rem_euclid(1.0);
    let (r, g, b) = hsl_to_rgb(adjusted_hue, adjusted_saturation, adjusted_lightness);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn hsl_to_rgb(hue: f64, saturation: f64, lightness: f64) -> (u8, u8, u8) {
    if saturation <= f64::EPSILON {
        let value = (lightness.clamp(0.0, 1.0) * 255.0).round() as u8;
        return (value, value, value);
    }
    let q = if lightness < 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let p = 2.0 * lightness - q;
    let channel = |mut t: f64| -> f64 {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (
        (channel(hue + 1.0 / 3.0) * 255.0).round() as u8,
        (channel(hue) * 255.0).round() as u8,
        (channel(hue - 1.0 / 3.0) * 255.0).round() as u8,
    )
}

#[derive(Debug, Error)]
pub enum OperationError {
    #[error("线路不存在：{0}")]
    UnknownLine(u32),
    #[error("轨道节点不存在：{0}")]
    UnknownNode(u32),
    #[error("车站不存在：{0}")]
    UnknownStation(u32),
    #[error("列车编组必须是 8A、6A、4A、8B、6B 或 4B")]
    InvalidComposition,
    #[error("线路至少需要两个路径点")]
    RouteTooShort,
    #[error("线路尚未形成可运行路径：{0}")]
    IncompleteRoute(String),
    #[error("路径点 {from} 与 {to} 之间没有可用轨道")]
    NoPath { from: u32, to: u32 },
    #[error("车站“{station}”可接入线路数已满（上限 {capacity}）")]
    StationLineCapacity { station: String, capacity: u8 },
    #[error("车站“{station}”站台仅 {platform} 节，无法停靠 {cars} 节编组")]
    PlatformTooShort {
        station: String,
        platform: u8,
        cars: u8,
    },
    #[error("车站“{station}”不存在股道 {track}")]
    InvalidPlatformTrack { station: String, track: u8 },
    #[error("线路不经过该车站")]
    StationNotOnLine,
    #[error("线路还没有完成建设，不能购置列车")]
    NoRollingStock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrainType {
    A,
    B,
}

impl TrainType {
    fn key(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
        }
    }

    fn code(self) -> char {
        match self {
            Self::A => 'A',
            Self::B => 'B',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainComposition {
    pub cars: u8,
    pub train_type: TrainType,
}

impl TrainComposition {
    pub fn parse(value: &str) -> Result<Self, OperationError> {
        let mut chars = value.trim().chars();
        let cars = chars.next().and_then(|ch| ch.to_digit(10)).unwrap_or(0) as u8;
        let train_type = match chars.next().map(|ch| ch.to_ascii_uppercase()) {
            Some('A') => TrainType::A,
            Some('B') => TrainType::B,
            _ => return Err(OperationError::InvalidComposition),
        };
        if chars.next().is_some() || ![4, 6, 8].contains(&cars) {
            return Err(OperationError::InvalidComposition);
        }
        Ok(Self { cars, train_type })
    }

    pub fn label(self) -> String {
        format!("{}{}", self.cars, self.train_type.code())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineWaypoint {
    pub node_id: u32,
    pub station_id: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitLine {
    pub id: u32,
    pub name: String,
    pub color: String,
    pub waypoints: Vec<LineWaypoint>,
    pub closed_loop: bool,
    pub route_nodes: Vec<u32>,
    pub route_edges: Vec<u32>,
    pub stop_station_ids: Vec<u32>,
    pub stop_route_indices: Vec<usize>,
    pub route_length_m: f64,
    pub train_composition: Option<TrainComposition>,
    pub train_count: u32,
    pub headway_s: f64,
    pub valid: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Train {
    pub id: u32,
    pub line_id: u32,
    pub composition: TrainComposition,
    pub composition_label: String,
    pub capacity: u32,
    pub max_speed_mps: f64,
    pub at_node_index: usize,
    pub from_index: usize,
    pub to_index: usize,
    pub progress_m: f64,
    pub direction: i8,
    pub current_edge_id: Option<u32>,
    pub speed_mps: f64,
    pub dwell_remaining_s: f64,
    pub pending_stop_processing: bool,
    pub blocked: bool,
    pub passenger_ids: Vec<u32>,
    pub x_m: f64,
    pub y_m: f64,
    pub heading_rad: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PassengerState {
    WalkingToStation {
        station_id: u32,
        remaining_s: f64,
        total_s: f64,
        from_x_m: f64,
        from_y_m: f64,
        to_x_m: f64,
        to_y_m: f64,
    },
    Waiting {
        station_id: u32,
    },
    OnTrain {
        train_id: u32,
    },
    Transferring {
        station_id: u32,
        remaining_s: f64,
        total_s: f64,
    },
    WalkingToDestination {
        remaining_s: f64,
        total_s: f64,
        from_x_m: f64,
        from_y_m: f64,
        to_x_m: f64,
        to_y_m: f64,
    },
}

// `#[serde(tag = "type")]` 保持快照 JSON 的内部标签结构，但 bincode 无法为这种枚举
// 派生反序列化。bincode 实际写入“标签字符串 + 变体字段”，这里按固定上限读取，
// 既兼容现有存档，也保持 JSON 输出不变。
const PASSENGER_STATE_MAX_FIELDS: usize = 8;

impl<'de> Deserialize<'de> for PassengerState {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_tuple(PASSENGER_STATE_MAX_FIELDS, PassengerStateVisitor)
    }
}

struct PassengerStateVisitor;

impl<'de> Visitor<'de> for PassengerStateVisitor {
    type Value = PassengerState;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("bincode 编码的乘客状态")
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let tag: String = next_passenger_field(&mut seq, 0)?;
        match tag.as_str() {
            "walkingToStation" => Ok(PassengerState::WalkingToStation {
                station_id: next_passenger_field(&mut seq, 1)?,
                remaining_s: next_passenger_field(&mut seq, 2)?,
                total_s: next_passenger_field(&mut seq, 3)?,
                from_x_m: next_passenger_field(&mut seq, 4)?,
                from_y_m: next_passenger_field(&mut seq, 5)?,
                to_x_m: next_passenger_field(&mut seq, 6)?,
                to_y_m: next_passenger_field(&mut seq, 7)?,
            }),
            "waiting" => Ok(PassengerState::Waiting {
                station_id: next_passenger_field(&mut seq, 1)?,
            }),
            "onTrain" => Ok(PassengerState::OnTrain {
                train_id: next_passenger_field(&mut seq, 1)?,
            }),
            "transferring" => Ok(PassengerState::Transferring {
                station_id: next_passenger_field(&mut seq, 1)?,
                remaining_s: next_passenger_field(&mut seq, 2)?,
                total_s: next_passenger_field(&mut seq, 3)?,
            }),
            "walkingToDestination" => Ok(PassengerState::WalkingToDestination {
                remaining_s: next_passenger_field(&mut seq, 1)?,
                total_s: next_passenger_field(&mut seq, 2)?,
                from_x_m: next_passenger_field(&mut seq, 3)?,
                from_y_m: next_passenger_field(&mut seq, 4)?,
                to_x_m: next_passenger_field(&mut seq, 5)?,
                to_y_m: next_passenger_field(&mut seq, 6)?,
            }),
            other => Err(de::Error::unknown_variant(
                other,
                &[
                    "walkingToStation",
                    "waiting",
                    "onTrain",
                    "transferring",
                    "walkingToDestination",
                ],
            )),
        }
    }
}

fn next_passenger_field<'de, A, T>(seq: &mut A, index: usize) -> Result<T, A::Error>
where
    A: SeqAccess<'de>,
    T: Deserialize<'de>,
{
    seq.next_element()?
        .ok_or_else(|| de::Error::invalid_length(index, &PassengerStateVisitor))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TripLeg {
    pub line_id: u32,
    pub board_station_id: u32,
    pub alight_station_id: u32,
    pub ride_time_s: f64,
}

type StationAccessCache = BTreeMap<u32, Vec<(u32, f64)>>;
type TripPlanOption = Option<(Vec<TripLeg>, f64)>;
type TripPlanCache = BTreeMap<(u32, u32), TripPlanOption>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passenger {
    pub id: u32,
    pub origin_building_id: u32,
    pub destination_building_id: u32,
    pub origin_x_m: f64,
    pub origin_y_m: f64,
    pub destination_x_m: f64,
    pub destination_y_m: f64,
    pub x_m: f64,
    pub y_m: f64,
    pub plan: Vec<TripLeg>,
    pub leg_index: usize,
    pub final_station_id: u32,
    pub destination_walk_s: f64,
    pub state: PassengerState,
    pub waiting_s: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassengerStateSnapshot {
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(rename = "station_id", skip_serializing_if = "Option::is_none")]
    pub station_id: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassengerSnapshot {
    pub id: u32,
    pub x_m: f64,
    pub y_m: f64,
    pub state: PassengerStateSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationsState {
    pub lines: Vec<TransitLine>,
    pub trains: Vec<Train>,
    pub passengers: Vec<Passenger>,
    next_line_id: u32,
    next_train_id: u32,
    next_passenger_id: u32,
    pub sim_time_s: f64,
    pub last_demand_hour: u64,
    rng: Rng,
    pub completed_trips: u64,
    pub total_wait_seconds: f64,
    #[serde(skip)]
    pending_demand: f64,
    #[serde(skip)]
    station_access_cache: StationAccessCache,
    #[serde(skip)]
    station_access_signature: u64,
    #[serde(skip)]
    trip_plan_cache: TripPlanCache,
    #[serde(skip)]
    trip_plan_signature: u64,
}

impl Default for OperationsState {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            trains: Vec::new(),
            passengers: Vec::new(),
            next_line_id: 1,
            next_train_id: 1,
            next_passenger_id: 1,
            sim_time_s: 0.0,
            last_demand_hour: 0,
            rng: Rng::new(0x5357_4946_544D_4554),
            completed_trips: 0,
            total_wait_seconds: 0.0,
            pending_demand: 0.0,
            station_access_cache: BTreeMap::new(),
            station_access_signature: 0,
            trip_plan_cache: BTreeMap::new(),
            trip_plan_signature: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationReport {
    pub completed_trips: u32,
    pub new_passengers: u32,
    pub fare_revenue: f64,
    pub average_wait_seconds: f64,
    pub active_passengers: u32,
    pub trains: u32,
    pub lines: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServicePlan {
    pub line_id: u32,
    pub composition: TrainComposition,
    pub train_count: u32,
    pub cost_delta: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineMutationOutcome {
    pub line_id: u32,
    pub valid: bool,
    pub waypoint_count: usize,
    pub error: Option<String>,
}

impl OperationsState {
    pub fn create_line(&mut self, name: &str, color: &str) -> u32 {
        let id = self.next_line_id.max(1);
        self.next_line_id = id.saturating_add(1);
        let palette_colour = line_palette_colour(id.saturating_sub(1));
        let use_palette = color.trim().is_empty();
        self.lines.push(TransitLine {
            id,
            name: if name.trim().is_empty() {
                format!("线路 {id}")
            } else {
                name.trim().to_owned()
            },
            color: if use_palette {
                palette_colour
            } else {
                color.trim().to_owned()
            },
            waypoints: Vec::new(),
            closed_loop: false,
            route_nodes: Vec::new(),
            route_edges: Vec::new(),
            stop_station_ids: Vec::new(),
            stop_route_indices: Vec::new(),
            route_length_m: 0.0,
            train_composition: None,
            train_count: 0,
            headway_s: 0.0,
            valid: false,
            error: Some("线路尚未设置路径点".to_owned()),
        });
        if use_palette {
            self.ensure_unique_line_colours();
        }
        id
    }

    pub fn ensure_unique_line_colours(&mut self) {
        let palette: BTreeSet<String> = (0..LINE_PALETTE_SIZE).map(line_palette_colour).collect();
        let mut seen = BTreeSet::new();
        let mut needs_normalize = false;
        for line in &self.lines {
            let normalized = line.color.trim().to_ascii_lowercase();
            if normalized.is_empty()
                || !seen.insert(normalized.clone())
                || !palette.contains(&normalized)
            {
                needs_normalize = true;
                break;
            }
        }
        if !needs_normalize {
            return;
        }
        let mut used = BTreeSet::new();
        let mut palette_index = 0_u32;
        for line in &mut self.lines {
            let mut colour = line_palette_colour(palette_index);
            while used.contains(&colour) {
                palette_index = palette_index.saturating_add(1);
                colour = line_palette_colour(palette_index);
            }
            line.color = colour.clone();
            used.insert(colour);
            palette_index = palette_index.saturating_add(1);
        }
    }

    pub fn line(&self, line_id: u32) -> Option<&TransitLine> {
        self.lines.iter().find(|line| line.id == line_id)
    }

    pub fn line_mut(&mut self, line_id: u32) -> Option<&mut TransitLine> {
        self.lines.iter_mut().find(|line| line.id == line_id)
    }

    pub fn add_line_waypoint(
        &mut self,
        line_id: u32,
        node_id: u32,
        infrastructure: &mut InfrastructureState,
        config: &GameConfig,
    ) -> Result<LineMutationOutcome, OperationError> {
        let line_index = self
            .lines
            .iter()
            .position(|line| line.id == line_id)
            .ok_or(OperationError::UnknownLine(line_id))?;
        let node = infrastructure
            .node(node_id)
            .ok_or(OperationError::UnknownNode(node_id))?;
        let mut candidate = self.lines[line_index].clone();
        if candidate
            .waypoints
            .last()
            .is_some_and(|waypoint| waypoint.node_id == node_id)
        {
            return Ok(mutation_outcome(&candidate));
        }
        if let Some(station_id) = node.station_id {
            let already_served = candidate
                .waypoints
                .iter()
                .any(|waypoint| waypoint.station_id == Some(station_id));
            if !already_served {
                let station = infrastructure
                    .station(station_id)
                    .ok_or(OperationError::UnknownStation(station_id))?;
                let distinct_lines = station
                    .assigned_lines
                    .iter()
                    .filter(|assignment| assignment.line_id != line_id)
                    .count() as u8;
                if distinct_lines >= station.line_capacity {
                    return Err(OperationError::StationLineCapacity {
                        station: station.name.clone(),
                        capacity: station.line_capacity,
                    });
                }
            }
        }
        candidate.waypoints.push(LineWaypoint {
            node_id,
            station_id: node.station_id,
        });
        match compute_line_route(&candidate, infrastructure, config) {
            Ok(route) => {
                apply_route(&mut candidate, route, config);
                self.lines[line_index] = candidate.clone();
                sync_platform_assignments(&candidate, infrastructure);
                Ok(mutation_outcome(&candidate))
            }
            Err(error) if candidate.waypoints.len() >= 2 => {
                Err(OperationError::IncompleteRoute(error.to_string()))
            }
            Err(_) => {
                apply_empty_route(&mut candidate, config);
                self.lines[line_index] = candidate.clone();
                sync_platform_assignments(&candidate, infrastructure);
                Ok(mutation_outcome(&candidate))
            }
        }
    }

    pub fn remove_last_line_waypoint(
        &mut self,
        line_id: u32,
        infrastructure: &mut InfrastructureState,
        config: &GameConfig,
    ) -> Result<LineMutationOutcome, OperationError> {
        let index = self
            .lines
            .iter()
            .position(|line| line.id == line_id)
            .ok_or(OperationError::UnknownLine(line_id))?;
        let mut candidate = self.lines[index].clone();
        if candidate.waypoints.pop().is_none() {
            return Ok(mutation_outcome(&candidate));
        }
        self.drop_line_service(line_id);
        if candidate.waypoints.len() < 2 {
            apply_empty_route(&mut candidate, config);
        } else if let Ok(route) = compute_line_route(&candidate, infrastructure, config) {
            apply_route(&mut candidate, route, config);
        } else {
            apply_empty_route(&mut candidate, config);
        }
        self.lines[index] = candidate.clone();
        sync_platform_assignments(&candidate, infrastructure);
        Ok(mutation_outcome(&candidate))
    }

    pub fn clear_line_waypoints(
        &mut self,
        line_id: u32,
        infrastructure: &mut InfrastructureState,
        config: &GameConfig,
    ) -> Result<LineMutationOutcome, OperationError> {
        let index = self
            .lines
            .iter()
            .position(|line| line.id == line_id)
            .ok_or(OperationError::UnknownLine(line_id))?;
        self.drop_line_service(line_id);
        let mut candidate = self.lines[index].clone();
        candidate.waypoints.clear();
        candidate.closed_loop = false;
        candidate.train_composition = None;
        candidate.train_count = 0;
        apply_empty_route(&mut candidate, config);
        self.lines[index] = candidate.clone();
        sync_platform_assignments(&candidate, infrastructure);
        Ok(mutation_outcome(&candidate))
    }

    pub fn set_line_loop(
        &mut self,
        line_id: u32,
        closed_loop: bool,
        infrastructure: &mut InfrastructureState,
        config: &GameConfig,
    ) -> Result<LineMutationOutcome, OperationError> {
        let index = self
            .lines
            .iter()
            .position(|line| line.id == line_id)
            .ok_or(OperationError::UnknownLine(line_id))?;
        let old = self.lines[index].clone();
        let mut candidate = old.clone();
        candidate.closed_loop = closed_loop;
        if candidate.waypoints.len() < 2 {
            apply_empty_route(&mut candidate, config);
            self.lines[index] = candidate.clone();
            return Ok(mutation_outcome(&candidate));
        }
        let route = compute_line_route(&candidate, infrastructure, config)
            .map_err(|error| OperationError::IncompleteRoute(error.to_string()))?;
        apply_route(&mut candidate, route, config);
        if !same_stop_sequence(&old, &candidate) {
            self.drop_line_service(line_id);
        }
        self.lines[index] = candidate.clone();
        sync_platform_assignments(&candidate, infrastructure);
        Ok(mutation_outcome(&candidate))
    }

    pub fn rebuild_all_routes(
        &mut self,
        infrastructure: &mut InfrastructureState,
        config: &GameConfig,
    ) {
        let ids: Vec<u32> = self.lines.iter().map(|line| line.id).collect();
        let mut respawn = Vec::new();
        for line_id in ids {
            let Some(index) = self.lines.iter().position(|line| line.id == line_id) else {
                continue;
            };
            let mut candidate = self.lines[index].clone();
            let old_edges = candidate.route_edges.clone();
            let route_changed;
            if candidate.waypoints.len() < 2 {
                apply_empty_route(&mut candidate, config);
                route_changed = !old_edges.is_empty();
            } else {
                match compute_line_route(&candidate, infrastructure, config) {
                    Ok(route) => {
                        route_changed = route.route_edges != old_edges;
                        apply_route(&mut candidate, route, config);
                    }
                    Err(error) => {
                        candidate.valid = false;
                        candidate.error = Some(error.to_string());
                        route_changed = true;
                    }
                }
            }
            if !candidate.valid && candidate.train_count > 0 {
                self.drop_line_service(line_id);
                candidate.train_count = 0;
                candidate.train_composition = None;
            } else if candidate.valid
                && route_changed
                && candidate.train_count > 0
                && candidate.train_composition.is_some()
            {
                respawn.push((
                    line_id,
                    candidate.train_composition.expect("已检查编组存在"),
                    candidate.train_count,
                ));
            }
            self.lines[index] = candidate.clone();
            sync_platform_assignments(&candidate, infrastructure);
        }
        for (line_id, composition, train_count) in respawn {
            let plan = ServicePlan {
                line_id,
                composition,
                train_count,
                cost_delta: 0.0,
            };
            let _ = self.apply_line_service(&plan, infrastructure, config);
        }
    }

    pub fn remove_station_waypoints(&mut self, station_id: u32) {
        for line in &mut self.lines {
            let before = line.waypoints.len();
            line.waypoints
                .retain(|waypoint| waypoint.station_id != Some(station_id));
            if line.waypoints.len() != before {
                line.valid = false;
                line.error = Some("线路站点已拆除".to_owned());
            }
        }
    }

    pub fn delete_line(&mut self, line_id: u32, infrastructure: &mut InfrastructureState) {
        self.drop_line_service(line_id);
        self.lines.retain(|line| line.id != line_id);
        for station in &mut infrastructure.stations {
            station
                .assigned_lines
                .retain(|assignment| assignment.line_id != line_id);
        }
    }

    pub fn set_line_platform(
        &self,
        line_id: u32,
        station_id: u32,
        track: u8,
        infrastructure: &mut InfrastructureState,
    ) -> Result<(), OperationError> {
        let line = self
            .line(line_id)
            .ok_or(OperationError::UnknownLine(line_id))?;
        if !line.stop_station_ids.contains(&station_id) {
            return Err(OperationError::StationNotOnLine);
        }
        let station = infrastructure
            .station_mut(station_id)
            .ok_or(OperationError::UnknownStation(station_id))?;
        if track >= station.total_tracks {
            return Err(OperationError::InvalidPlatformTrack {
                station: station.name.clone(),
                track,
            });
        }
        if let Some(assignment) = station
            .assigned_lines
            .iter_mut()
            .find(|assignment| assignment.line_id == line_id)
        {
            assignment.track = track;
        } else {
            station
                .assigned_lines
                .push(LinePlatformAssignment { line_id, track });
        }
        Ok(())
    }

    pub fn plan_line_service(
        &self,
        line_id: u32,
        composition: TrainComposition,
        train_count: u32,
        infrastructure: &InfrastructureState,
        config: &GameConfig,
    ) -> Result<ServicePlan, OperationError> {
        let line = self
            .line(line_id)
            .ok_or(OperationError::UnknownLine(line_id))?;
        if train_count > 0 {
            if !line.valid || line.stop_station_ids.len() < 2 || line.route_nodes.len() < 2 {
                return Err(OperationError::NoRollingStock);
            }
            for station_id in &line.stop_station_ids {
                let station = infrastructure
                    .station(*station_id)
                    .ok_or(OperationError::UnknownStation(*station_id))?;
                if station.platform_length_cars < composition.cars {
                    return Err(OperationError::PlatformTooShort {
                        station: station.name.clone(),
                        platform: station.platform_length_cars,
                        cars: composition.cars,
                    });
                }
            }
        }
        let train_spec = config
            .trains
            .get(composition.train_type.key())
            .ok_or(OperationError::NoRollingStock)?;
        let new_unit_cost = train_spec.cost_per_car * composition.cars as f64;
        let old_unit_cost = line
            .train_composition
            .and_then(|old| {
                config
                    .trains
                    .get(old.train_type.key())
                    .map(|spec| spec.cost_per_car * old.cars as f64)
            })
            .unwrap_or(0.0);
        let cost_delta =
            new_unit_cost * train_count as f64 - old_unit_cost * line.train_count as f64 * 0.35;
        Ok(ServicePlan {
            line_id,
            composition,
            train_count,
            cost_delta,
        })
    }

    pub fn apply_line_service(
        &mut self,
        plan: &ServicePlan,
        infrastructure: &InfrastructureState,
        config: &GameConfig,
    ) -> Result<(), OperationError> {
        let index = self
            .lines
            .iter()
            .position(|line| line.id == plan.line_id)
            .ok_or(OperationError::UnknownLine(plan.line_id))?;
        let removed_train_ids: BTreeSet<u32> = self
            .trains
            .iter()
            .filter(|train| train.line_id == plan.line_id)
            .map(|train| train.id)
            .collect();
        if plan.train_count == 0 {
            self.passengers
                .retain(|passenger| !passenger.plan.iter().any(|leg| leg.line_id == plan.line_id));
        } else if !removed_train_ids.is_empty() {
            self.passengers.retain(|passenger| match passenger.state {
                PassengerState::OnTrain { train_id } => !removed_train_ids.contains(&train_id),
                _ => true,
            });
        }
        self.trains.retain(|train| train.line_id != plan.line_id);

        let train_spec = config
            .trains
            .get(plan.composition.train_type.key())
            .ok_or(OperationError::NoRollingStock)?;
        let capacity = train_spec
            .capacity_per_car
            .saturating_mul(plan.composition.cars as u32);
        let max_speed_mps = train_spec.speed_meters_per_second as f64 * 0.72;

        {
            let line = &mut self.lines[index];
            line.train_composition = Some(plan.composition);
            line.train_count = plan.train_count;
            if plan.train_count == 0 {
                line.headway_s = 0.0;
                return Ok(());
            }
        }

        let route_nodes = self.lines[index].route_nodes.clone();
        let stop_route_indices = self.lines[index].stop_route_indices.clone();
        let first_node = infrastructure
            .node(route_nodes[0])
            .ok_or(OperationError::UnknownNode(route_nodes[0]))?;
        for _ in 0..plan.train_count {
            let id = self.next_train_id.max(1);
            self.next_train_id = id.saturating_add(1);
            self.trains.push(Train {
                id,
                line_id: plan.line_id,
                composition: plan.composition,
                composition_label: plan.composition.label(),
                capacity,
                max_speed_mps,
                at_node_index: 0,
                from_index: 0,
                to_index: 0,
                progress_m: 0.0,
                direction: 1,
                current_edge_id: None,
                speed_mps: 0.0,
                dwell_remaining_s: 0.6,
                pending_stop_processing: stop_route_indices.contains(&0),
                blocked: false,
                passenger_ids: Vec::new(),
                x_m: first_node.x_m,
                y_m: first_node.y_m,
                heading_rad: first_node.heading_rad.unwrap_or(0.0),
            });
        }
        refresh_line_headway(&mut self.lines[index], config);
        Ok(())
    }

    fn drop_line_service(&mut self, line_id: u32) {
        self.trains.retain(|train| train.line_id != line_id);
        self.passengers
            .retain(|passenger| !passenger.plan.iter().any(|leg| leg.line_id == line_id));
        if let Some(line) = self.line_mut(line_id) {
            line.train_count = 0;
            line.train_composition = None;
            line.headway_s = 0.0;
        }
    }
}

fn mutation_outcome(line: &TransitLine) -> LineMutationOutcome {
    LineMutationOutcome {
        line_id: line.id,
        valid: line.valid,
        waypoint_count: line.waypoints.len(),
        error: line.error.clone(),
    }
}

#[derive(Debug, Clone)]
struct RouteComputation {
    route_nodes: Vec<u32>,
    route_edges: Vec<u32>,
    stop_station_ids: Vec<u32>,
    stop_route_indices: Vec<usize>,
    route_length_m: f64,
}

#[derive(Debug, Clone, Copy)]
struct AdjacentEdge {
    to: u32,
    edge_id: u32,
    cost: u64,
}

fn build_adjacency(infrastructure: &InfrastructureState) -> BTreeMap<u32, Vec<AdjacentEdge>> {
    let mut adjacency: BTreeMap<u32, Vec<AdjacentEdge>> = BTreeMap::new();
    for edge in &infrastructure.edges {
        let penalty = 10.0 - edge.priority.min(5) as f64 * 0.75;
        let base_cost = (edge.length_m * penalty).max(1.0) as u64;
        let forward = AdjacentEdge {
            to: edge.to_node_id,
            edge_id: edge.id,
            cost: base_cost,
        };
        let backward = AdjacentEdge {
            to: edge.from_node_id,
            edge_id: edge.id,
            cost: base_cost,
        };
        match edge.direction {
            EdgeDirection::Bidirectional => {
                adjacency
                    .entry(edge.from_node_id)
                    .or_default()
                    .push(forward);
                adjacency.entry(edge.to_node_id).or_default().push(backward);
            }
            EdgeDirection::Forward => {
                adjacency
                    .entry(edge.from_node_id)
                    .or_default()
                    .push(forward);
            }
            EdgeDirection::Backward => {
                adjacency.entry(edge.to_node_id).or_default().push(backward);
            }
        }
    }
    for edges in adjacency.values_mut() {
        edges.sort_by_key(|entry| (entry.to, entry.edge_id));
    }
    adjacency
}

fn find_node_path(
    adjacency: &BTreeMap<u32, Vec<AdjacentEdge>>,
    from: u32,
    to: u32,
) -> Option<(Vec<u32>, Vec<u32>)> {
    if from == to {
        return Some((vec![from], Vec::new()));
    }
    let mut distances = BTreeMap::new();
    let mut previous: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    let mut queue = BinaryHeap::new();
    distances.insert(from, 0_u64);
    queue.push(Reverse((0_u64, from)));
    while let Some(Reverse((distance, node))) = queue.pop() {
        if node == to {
            break;
        }
        if distances.get(&node).copied().unwrap_or(u64::MAX) < distance {
            continue;
        }
        for edge in adjacency.get(&node).into_iter().flatten() {
            let next_distance = distance.saturating_add(edge.cost);
            if next_distance < distances.get(&edge.to).copied().unwrap_or(u64::MAX) {
                distances.insert(edge.to, next_distance);
                previous.insert(edge.to, (node, edge.edge_id));
                queue.push(Reverse((next_distance, edge.to)));
            }
        }
    }
    if !distances.contains_key(&to) {
        return None;
    }
    let mut nodes = vec![to];
    let mut edges = Vec::new();
    let mut cursor = to;
    while cursor != from {
        let (parent, edge_id) = previous.get(&cursor).copied()?;
        edges.push(edge_id);
        nodes.push(parent);
        cursor = parent;
    }
    nodes.reverse();
    edges.reverse();
    Some((nodes, edges))
}

fn compute_line_route(
    line: &TransitLine,
    infrastructure: &InfrastructureState,
    _config: &GameConfig,
) -> Result<RouteComputation, String> {
    if line.waypoints.len() < 2 {
        return Err("至少需要两个路径点".to_owned());
    }
    for waypoint in &line.waypoints {
        if infrastructure.node(waypoint.node_id).is_none() {
            return Err(format!("路径点节点 {} 不存在", waypoint.node_id));
        }
    }
    let adjacency = build_adjacency(infrastructure);
    let pairs = line.waypoints.len() - 1 + usize::from(line.closed_loop);
    let mut route_nodes = vec![line.waypoints[0].node_id];
    let mut route_edges = Vec::new();
    for pair_index in 0..pairs {
        let from_waypoint = &line.waypoints[pair_index];
        let to_waypoint = if pair_index + 1 < line.waypoints.len() {
            &line.waypoints[pair_index + 1]
        } else {
            &line.waypoints[0]
        };
        let (nodes, edges) = find_node_path(&adjacency, from_waypoint.node_id, to_waypoint.node_id)
            .ok_or_else(|| {
                format!(
                    "路径点 {} 与 {} 之间没有可用轨道",
                    from_waypoint.node_id, to_waypoint.node_id
                )
            })?;
        route_edges.extend(edges);
        if pair_index + 1 < line.waypoints.len() {
            route_nodes.extend(nodes.into_iter().skip(1));
        }
    }

    let mut stop_station_ids = Vec::new();
    let mut stop_route_indices = Vec::new();
    let mut cursor = 0;
    for waypoint in &line.waypoints {
        let found =
            (cursor..route_nodes.len()).find(|&index| route_nodes[index] == waypoint.node_id);
        if let Some(index) = found {
            cursor = index + 1;
            if let Some(station_id) = waypoint.station_id {
                stop_station_ids.push(station_id);
                stop_route_indices.push(index);
            }
        }
    }

    let mut route_length_m = 0.0;
    for edge_id in &route_edges {
        let edge = infrastructure
            .edge(*edge_id)
            .ok_or_else(|| format!("线路引用了不存在的轨道段 {edge_id}"))?;
        route_length_m += edge.length_m;
    }
    Ok(RouteComputation {
        route_nodes,
        route_edges,
        stop_station_ids,
        stop_route_indices,
        route_length_m,
    })
}

fn apply_route(line: &mut TransitLine, route: RouteComputation, config: &GameConfig) {
    line.route_nodes = route.route_nodes;
    line.route_edges = route.route_edges;
    line.stop_station_ids = route.stop_station_ids;
    line.stop_route_indices = route.stop_route_indices;
    line.route_length_m = route.route_length_m;
    line.valid = true;
    line.error = None;
    refresh_line_headway(line, config);
}

fn apply_empty_route(line: &mut TransitLine, _config: &GameConfig) {
    line.route_nodes.clear();
    line.route_edges.clear();
    line.stop_station_ids.clear();
    line.stop_route_indices.clear();
    line.route_length_m = 0.0;
    line.valid = false;
    line.error = Some(if line.waypoints.len() < 2 {
        "至少需要两个路径点".to_owned()
    } else {
        "线路尚未形成可运行路径".to_owned()
    });
    line.headway_s = 0.0;
}

fn same_stop_sequence(a: &TransitLine, b: &TransitLine) -> bool {
    a.stop_station_ids == b.stop_station_ids
}

fn sync_platform_assignments(line: &TransitLine, infrastructure: &mut InfrastructureState) {
    let mut served: BTreeSet<u32> = line.stop_station_ids.iter().copied().collect();
    served.extend(
        line.waypoints
            .iter()
            .filter_map(|waypoint| waypoint.station_id),
    );
    for station in &mut infrastructure.stations {
        let is_served = served.contains(&station.id);
        if !is_served {
            station
                .assigned_lines
                .retain(|assignment| assignment.line_id != line.id);
            continue;
        }
        if station
            .assigned_lines
            .iter()
            .any(|assignment| assignment.line_id == line.id)
        {
            continue;
        }
        let track_count = station.total_tracks.max(1);
        let mut best_track = 0_u8;
        let mut best_count = usize::MAX;
        for track in 0..track_count {
            let count = station
                .assigned_lines
                .iter()
                .filter(|assignment| assignment.track == track)
                .count();
            if count < best_count {
                best_count = count;
                best_track = track;
            }
        }
        station.assigned_lines.push(LinePlatformAssignment {
            line_id: line.id,
            track: best_track,
        });
    }
}

fn refresh_line_headway(line: &mut TransitLine, config: &GameConfig) {
    if line.train_count == 0 || !line.valid {
        line.headway_s = 0.0;
        return;
    }
    let speed = line
        .train_composition
        .and_then(|composition| {
            config
                .trains
                .get(composition.train_type.key())
                .map(|spec| spec.speed_meters_per_second as f64 * 0.72)
        })
        .unwrap_or(54.0)
        .max(20.0);
    let travel = line.route_length_m / speed;
    let dwell = line.stop_station_ids.len() as f64 * 6.0;
    let cycle = (travel + dwell) * if line.closed_loop { 1.0 } else { 2.0 };
    line.headway_s = (cycle / line.train_count as f64).max(8.0);
}

type TransitState = (u32, u32);
type PredecessorMap = BTreeMap<TransitState, (Option<TransitState>, RouteAction)>;

#[derive(Debug, Clone)]
struct ActiveLineInfo {
    line_id: u32,
    stops: Vec<u32>,
    stop_index: BTreeMap<u32, usize>,
    stop_distances: Vec<f64>,
    route_length_m: f64,
    max_speed_mps: f64,
    headway_s: f64,
    closed_loop: bool,
}

#[derive(Debug, Clone)]
enum RouteAction {
    Ride {
        from: u32,
        to: u32,
        line_id: u32,
        ride_time_s: f64,
    },
    Transfer {
        station_id: u32,
        to_line_id: u32,
    },
}

fn active_line_infos(
    operations: &OperationsState,
    infrastructure: &InfrastructureState,
    config: &GameConfig,
) -> Vec<ActiveLineInfo> {
    let mut active = Vec::new();
    for line in &operations.lines {
        if !line.valid || line.train_count == 0 || line.stop_station_ids.len() < 2 {
            continue;
        }
        let Some(composition) = line.train_composition else {
            continue;
        };
        let Some(spec) = config.trains.get(composition.train_type.key()) else {
            continue;
        };
        let mut prefix = vec![0.0_f64; line.route_edges.len() + 1];
        for (index, edge_id) in line.route_edges.iter().enumerate() {
            let length = infrastructure
                .edge(*edge_id)
                .map(|edge| edge.length_m)
                .unwrap_or(0.0);
            prefix[index + 1] = prefix[index] + length;
        }
        let stop_distances = line
            .stop_route_indices
            .iter()
            .map(|&route_index| prefix.get(route_index).copied().unwrap_or(0.0))
            .collect::<Vec<_>>();
        let stop_index = line
            .stop_station_ids
            .iter()
            .enumerate()
            .map(|(index, station_id)| (*station_id, index))
            .collect();
        active.push(ActiveLineInfo {
            line_id: line.id,
            stops: line.stop_station_ids.clone(),
            stop_index,
            stop_distances,
            route_length_m: line.route_length_m,
            max_speed_mps: spec.speed_meters_per_second as f64 * 0.72,
            headway_s: line.headway_s.max(8.0),
            closed_loop: line.closed_loop,
        });
    }
    active
}

fn walking_metrics(world: &World, from: (f64, f64), to: (f64, f64)) -> Option<(f64, f64)> {
    let direct = (from.0 - to.0).hypot(from.1 - to.1);
    if direct <= 1.0 {
        return Some((0.0, 0.0));
    }
    if direct > MAX_WALK_RADIUS_M {
        return None;
    }
    let samples = ((direct / world.cell_m / 2.0).ceil() as usize).clamp(8, 32);
    let mut total_multiplier = 0.0;
    for step in 1..samples {
        let t = step as f64 / samples as f64;
        let x = from.0 + (to.0 - from.0) * t;
        let y = from.1 + (to.1 - from.1) * t;
        let (cell_x, cell_y) = world.world_to_cell(x, y)?;
        let multiplier = if world.water_at(cell_x, cell_y) != WaterKind::None {
            6.0
        } else {
            match world.surface_at(cell_x, cell_y) {
                SurfaceKind::Mountain => 2.8,
                SurfaceKind::ExposedRock => 1.35,
                SurfaceKind::Sand => 1.08,
                SurfaceKind::Soil | SurfaceKind::Water => 1.0,
            }
        };
        total_multiplier += multiplier;
    }
    let average_multiplier = total_multiplier / (samples - 1).max(1) as f64;
    let equivalent_distance = direct * average_multiplier;
    Some((equivalent_distance, equivalent_distance / WALK_SPEED_MPS))
}

fn platform_transfer_time(
    infrastructure: &InfrastructureState,
    station_id: u32,
    from_line: u32,
    to_line: u32,
) -> f64 {
    let Some(station) = infrastructure.station(station_id) else {
        return 90.0;
    };
    let from_track = station
        .assigned_lines
        .iter()
        .find(|assignment| assignment.line_id == from_line)
        .map(|assignment| assignment.track);
    let to_track = station
        .assigned_lines
        .iter()
        .find(|assignment| assignment.line_id == to_line)
        .map(|assignment| assignment.track);
    let (Some(from_track), Some(to_track)) = (from_track, to_track) else {
        return 90.0;
    };
    if from_track == to_track {
        return 6.0;
    }
    let from_group = station
        .platform_groups
        .iter()
        .find(|group| group.tracks.contains(&from_track));
    let to_group = station
        .platform_groups
        .iter()
        .find(|group| group.tracks.contains(&to_track));
    match (from_group, to_group) {
        (Some(a), Some(b)) if a.id == b.id && a.kind == "island" => 8.0,
        (Some(a), Some(b)) if a.level != b.level => 135.0,
        (Some(a), Some(b)) if a.kind == "side" && b.kind == "side" => 75.0,
        _ => 90.0,
    }
}

fn build_station_lines(active_lines: &[ActiveLineInfo]) -> BTreeMap<u32, Vec<usize>> {
    let mut station_lines: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (line_index, line) in active_lines.iter().enumerate() {
        for station_id in &line.stops {
            station_lines
                .entry(*station_id)
                .or_default()
                .push(line_index);
        }
    }
    station_lines
}

fn nearest_station_candidates(
    world: &World,
    stations: &[Station],
    point: (f64, f64),
) -> Vec<(u32, f64)> {
    let mut nearby: Vec<(u32, f64, f64, f64)> = stations
        .iter()
        .filter_map(|station| {
            let direct = (point.0 - station.x_m).hypot(point.1 - station.y_m);
            (direct <= MAX_WALK_RADIUS_M).then_some((station.id, station.x_m, station.y_m, direct))
        })
        .collect();
    nearby.sort_by(|a, b| a.3.total_cmp(&b.3));
    nearby.truncate(DEMAND_STATION_SHORTLIST);
    let mut candidates: Vec<(u32, f64)> = nearby
        .into_iter()
        .filter_map(|(station_id, x_m, y_m, _)| {
            let (_, time) = walking_metrics(world, point, (x_m, y_m))?;
            Some((station_id, time))
        })
        .collect();
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
    candidates.truncate(DEMAND_ROUTED_STATIONS);
    candidates
}

fn mix_signature(hash: &mut u64, value: u64) {
    *hash ^= value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    *hash = hash
        .rotate_left(27)
        .wrapping_mul(0x3C79_AC49_2BA7_B653)
        .wrapping_add(0x1C69_B3F7_4AC4_AE35);
}

fn station_access_signature(infrastructure: &InfrastructureState) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for station in &infrastructure.stations {
        mix_signature(&mut hash, station.id as u64);
        mix_signature(&mut hash, station.x_m.to_bits());
        mix_signature(&mut hash, station.y_m.to_bits());
    }
    hash
}

fn trip_plan_signature(
    active_lines: &[ActiveLineInfo],
    infrastructure: &InfrastructureState,
) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for line in active_lines {
        mix_signature(&mut hash, line.line_id as u64);
        mix_signature(&mut hash, u64::from(line.closed_loop));
        mix_signature(&mut hash, line.route_length_m.to_bits());
        mix_signature(&mut hash, line.max_speed_mps.to_bits());
        mix_signature(&mut hash, line.headway_s.to_bits());
        for stop in &line.stops {
            mix_signature(&mut hash, *stop as u64);
        }
        for distance in &line.stop_distances {
            mix_signature(&mut hash, distance.to_bits());
        }
    }
    for station in &infrastructure.stations {
        mix_signature(&mut hash, station.id as u64);
        for assignment in &station.assigned_lines {
            mix_signature(&mut hash, assignment.line_id as u64);
            mix_signature(&mut hash, assignment.track as u64);
        }
        for group in &station.platform_groups {
            mix_signature(&mut hash, group.id as u64);
            mix_signature(&mut hash, group.level as u64);
            mix_signature(&mut hash, u64::from(group.kind == "island"));
            for track in &group.tracks {
                mix_signature(&mut hash, *track as u64);
            }
        }
    }
    hash
}

fn plan_transit_trip(
    infrastructure: &InfrastructureState,
    active_lines: &[ActiveLineInfo],
    station_lines: &BTreeMap<u32, Vec<usize>>,
    origin_station: u32,
    destination_station: u32,
) -> TripPlanOption {
    if origin_station == destination_station {
        return Some((Vec::new(), 0.0));
    }
    let origin_lines = station_lines.get(&origin_station)?;
    if !station_lines.contains_key(&destination_station) || origin_lines.is_empty() {
        return None;
    }

    let mut distances: BTreeMap<TransitState, u64> = BTreeMap::new();
    let mut previous: PredecessorMap = BTreeMap::new();
    let mut queue: BinaryHeap<Reverse<(u64, u32, u32)>> = BinaryHeap::new();

    for &line_index in origin_lines {
        let line = &active_lines[line_index];
        let cost = ((line.headway_s * 0.5) * 1000.0).round() as u64;
        let state = (origin_station, line.line_id);
        if cost < distances.get(&state).copied().unwrap_or(u64::MAX) {
            distances.insert(state, cost);
            previous.insert(
                state,
                (
                    None,
                    RouteAction::Transfer {
                        station_id: origin_station,
                        to_line_id: line.line_id,
                    },
                ),
            );
            queue.push(Reverse((cost, state.0, state.1)));
        }
    }

    let mut end_state = None;
    while let Some(Reverse((cost, station_id, line_id))) = queue.pop() {
        let state = (station_id, line_id);
        if distances.get(&state).copied().unwrap_or(u64::MAX) < cost {
            continue;
        }
        if station_id == destination_station {
            end_state = Some(state);
            break;
        }
        let Some(line_index) = active_lines.iter().position(|line| line.line_id == line_id) else {
            continue;
        };
        let line = &active_lines[line_index];
        let Some(&stop_position) = line.stop_index.get(&station_id) else {
            continue;
        };

        // Ride along the same line to all other stops without allocating a temporary index list.
        let ride_count = line.stops.len();
        for step in 0..ride_count.saturating_sub(1) {
            let (next_stop, intermediate_stops) = if line.closed_loop {
                let relative = step + 1;
                (
                    (stop_position + relative) % ride_count,
                    relative.saturating_sub(1),
                )
            } else {
                let next_stop = if step < stop_position { step } else { step + 1 };
                (
                    next_stop,
                    next_stop.abs_diff(stop_position).saturating_sub(1),
                )
            };
            let next_station = line.stops[next_stop];
            let distance = if line.closed_loop {
                let from_distance = line.stop_distances[stop_position];
                let to_distance = line.stop_distances[next_stop];
                if next_stop > stop_position {
                    to_distance - from_distance
                } else {
                    line.route_length_m - (from_distance - to_distance)
                }
            } else {
                (line.stop_distances[next_stop] - line.stop_distances[stop_position]).abs()
            };
            let ride_time = distance / line.max_speed_mps + intermediate_stops as f64 * 5.0;
            let next_cost = cost.saturating_add((ride_time * 1000.0).round() as u64);
            let next_state = (next_station, line_id);
            if next_cost < distances.get(&next_state).copied().unwrap_or(u64::MAX) {
                distances.insert(next_state, next_cost);
                previous.insert(
                    next_state,
                    (
                        Some(state),
                        RouteAction::Ride {
                            from: station_id,
                            to: next_station,
                            line_id,
                            ride_time_s: ride_time,
                        },
                    ),
                );
                queue.push(Reverse((next_cost, next_state.0, next_state.1)));
            }
        }

        // Transfer to another active line at this station.
        if let Some(lines_here) = station_lines.get(&station_id) {
            for &next_line_index in lines_here {
                let next_line = &active_lines[next_line_index];
                if next_line.line_id == line_id {
                    continue;
                }
                let transfer_time =
                    platform_transfer_time(infrastructure, station_id, line_id, next_line.line_id)
                        + next_line.headway_s * 0.5;
                let next_cost = cost.saturating_add((transfer_time * 1000.0).round() as u64);
                let next_state = (station_id, next_line.line_id);
                if next_cost < distances.get(&next_state).copied().unwrap_or(u64::MAX) {
                    distances.insert(next_state, next_cost);
                    previous.insert(
                        next_state,
                        (
                            Some(state),
                            RouteAction::Transfer {
                                station_id,
                                to_line_id: next_line.line_id,
                            },
                        ),
                    );
                    queue.push(Reverse((next_cost, next_state.0, next_state.1)));
                }
            }
        }
    }

    let end_state = end_state?;
    let total_time_s = distances.get(&end_state).copied()? as f64 / 1000.0;
    reconstruct_legs(&previous, origin_station, end_state).map(|legs| (legs, total_time_s))
}

fn reconstruct_legs(
    previous: &PredecessorMap,
    origin_station: u32,
    end_state: TransitState,
) -> Option<Vec<TripLeg>> {
    let mut actions = Vec::new();
    let mut cursor = end_state;
    let mut guard = 0;
    while let Some((parent, action)) = previous.get(&cursor) {
        guard += 1;
        if guard > 512 {
            return None;
        }
        match action {
            RouteAction::Transfer {
                station_id,
                to_line_id,
            } if parent.is_none() => {
                let _ = (station_id, to_line_id);
                break;
            }
            _ => actions.push(action.clone()),
        }
        cursor = (*parent)?;
    }
    actions.reverse();
    let start_line = previous.get(&end_state).and_then(|_| {
        let mut cursor = end_state;
        let mut first = None;
        for _ in 0..512 {
            let (parent, action) = previous.get(&cursor)?;
            if parent.is_none() {
                if let RouteAction::Transfer { to_line_id, .. } = action {
                    first = Some(*to_line_id);
                }
                break;
            }
            cursor = (*parent)?;
        }
        first
    })?;
    let mut legs = Vec::new();
    let mut current_line = start_line;
    let mut board_station = origin_station;
    let mut alight_station = origin_station;
    let mut ride_time = 0.0;
    for action in actions {
        match action {
            RouteAction::Ride {
                from,
                to,
                line_id,
                ride_time_s,
            } => {
                if line_id != current_line {
                    current_line = line_id;
                    board_station = from;
                    ride_time = 0.0;
                }
                alight_station = to;
                ride_time += ride_time_s;
            }
            RouteAction::Transfer {
                station_id,
                to_line_id,
            } => {
                if alight_station != board_station && ride_time > 0.0 {
                    legs.push(TripLeg {
                        line_id: current_line,
                        board_station_id: board_station,
                        alight_station_id: alight_station,
                        ride_time_s: ride_time,
                    });
                }
                current_line = to_line_id;
                board_station = station_id;
                alight_station = station_id;
                ride_time = 0.0;
            }
        }
    }
    if alight_station != board_station && ride_time > 0.0 {
        legs.push(TripLeg {
            line_id: current_line,
            board_station_id: board_station,
            alight_station_id: alight_station,
            ride_time_s: ride_time,
        });
    }
    Some(legs)
}

fn building_weight(building: &Building) -> f64 {
    match building.kind {
        BuildingKind::Residential => building.residents.max(1) as f64,
        BuildingKind::Workplace => building.jobs.max(1) as f64 * 1.15,
        BuildingKind::Mall => building.jobs.max(1) as f64 * 0.80,
        BuildingKind::Hospital => building.jobs.max(1) as f64 * 0.35,
    }
}

fn pick_weighted_building(
    buildings: &[Building],
    rng: &mut Rng,
    predicate: impl Fn(&Building) -> bool,
) -> Option<usize> {
    let eligible: Vec<(usize, f64)> = buildings
        .iter()
        .enumerate()
        .filter(|(_, building)| predicate(building))
        .map(|(index, building)| (index, building_weight(building)))
        .collect();
    if eligible.is_empty() {
        return None;
    }
    let total: f64 = eligible.iter().map(|(_, weight)| *weight).sum();
    let mut roll = rng.next_f32() as f64 * total;
    for (index, weight) in &eligible {
        roll -= *weight;
        if roll <= 0.0 {
            return Some(*index);
        }
    }
    eligible.last().map(|(index, _)| *index)
}

fn generate_demand(
    operations: &mut OperationsState,
    city: &CityState,
    infrastructure: &InfrastructureState,
    config: &GameConfig,
    world: &World,
    elapsed_ms: u64,
) -> u32 {
    let current_hour = elapsed_ms / 1_000;
    let active_lines = active_line_infos(operations, infrastructure, config);
    if active_lines.is_empty() {
        operations.last_demand_hour = current_hour;
        operations.pending_demand = 0.0;
        return 0;
    }
    let population = city.summary().population;
    if population == 0 {
        operations.last_demand_hour = current_hour;
        operations.pending_demand = 0.0;
        return 0;
    }
    if current_hour > operations.last_demand_hour {
        let elapsed_hours = current_hour - operations.last_demand_hour;
        operations.last_demand_hour = current_hour;
        let trips_per_hour = ((population as f64 / 90.0).round() as usize).max(2);
        operations.pending_demand += trips_per_hour as f64 * elapsed_hours as f64;
    }
    let task_count = operations
        .pending_demand
        .floor()
        .min(MAX_DEMAND_BATCH_PER_STEP as f64) as usize;
    if task_count == 0 {
        return 0;
    }
    operations.pending_demand -= task_count as f64;

    let access_signature = station_access_signature(infrastructure);
    if operations.station_access_signature != access_signature {
        operations.station_access_cache.clear();
        operations.station_access_signature = access_signature;
    }
    let plan_signature = trip_plan_signature(&active_lines, infrastructure);
    if operations.trip_plan_signature != plan_signature {
        operations.trip_plan_cache.clear();
        operations.trip_plan_signature = plan_signature;
    }
    let station_lines = build_station_lines(&active_lines);
    let mut rng = operations.rng.clone();
    let mut generated = 0_u32;

    struct PlannedOption {
        origin_station_id: u32,
        destination_station_id: u32,
        origin_walk_s: f64,
        destination_walk_s: f64,
        plan: Vec<TripLeg>,
        total_time_s: f64,
    }

    for _ in 0..task_count {
        let Some(origin_index) =
            pick_weighted_building(&city.buildings, &mut rng, |_building| true)
        else {
            continue;
        };
        let origin = &city.buildings[origin_index];
        let preferred_kind = match origin.kind {
            BuildingKind::Residential => {
                let roll = rng.next_f32();
                if roll < 0.52 {
                    BuildingKind::Workplace
                } else if roll < 0.86 {
                    BuildingKind::Mall
                } else {
                    BuildingKind::Hospital
                }
            }
            BuildingKind::Workplace | BuildingKind::Mall | BuildingKind::Hospital => {
                BuildingKind::Residential
            }
        };
        let destination_index = pick_weighted_building(&city.buildings, &mut rng, |building| {
            building.id != origin.id && building.kind == preferred_kind
        })
        .or_else(|| {
            pick_weighted_building(&city.buildings, &mut rng, |building| {
                building.id != origin.id
            })
        });
        let Some(destination_index) = destination_index else {
            continue;
        };
        let destination = &city.buildings[destination_index];
        let origins = operations
            .station_access_cache
            .entry(origin.id)
            .or_insert_with(|| {
                nearest_station_candidates(
                    world,
                    &infrastructure.stations,
                    (origin.x_m, origin.y_m),
                )
            })
            .clone();
        let destinations = operations
            .station_access_cache
            .entry(destination.id)
            .or_insert_with(|| {
                nearest_station_candidates(
                    world,
                    &infrastructure.stations,
                    (destination.x_m, destination.y_m),
                )
            })
            .clone();
        if origins.is_empty() || destinations.is_empty() {
            continue;
        }

        let mut options = Vec::new();
        for &(origin_station_id, origin_walk_s) in &origins {
            for &(destination_station_id, destination_walk_s) in &destinations {
                if origin_station_id == destination_station_id {
                    continue;
                }
                let plan_data = operations
                    .trip_plan_cache
                    .entry((origin_station_id, destination_station_id))
                    .or_insert_with(|| {
                        plan_transit_trip(
                            infrastructure,
                            &active_lines,
                            &station_lines,
                            origin_station_id,
                            destination_station_id,
                        )
                    });
                let Some((plan, transit_time_s)) = plan_data else {
                    continue;
                };
                if plan.is_empty() {
                    continue;
                }
                options.push(PlannedOption {
                    origin_station_id,
                    destination_station_id,
                    origin_walk_s,
                    destination_walk_s,
                    plan: plan.clone(),
                    total_time_s: origin_walk_s + destination_walk_s + *transit_time_s,
                });
            }
        }
        if options.is_empty() {
            continue;
        }
        let best_time = options
            .iter()
            .map(|option| option.total_time_s)
            .fold(f64::INFINITY, f64::min);
        let weights: Vec<f64> = options
            .iter()
            .map(|option| {
                let delta = option.total_time_s - best_time;
                1.0 / (1.0 + delta / 85.0).powi(2)
            })
            .collect();
        let total_weight: f64 = weights.iter().sum();
        let mut roll = rng.next_f32() as f64 * total_weight;
        let mut chosen_index = 0;
        for (index, weight) in weights.iter().enumerate() {
            roll -= *weight;
            if roll <= 0.0 {
                chosen_index = index;
                break;
            }
        }
        let option = &options[chosen_index];
        let Some(origin_station) = infrastructure.station(option.origin_station_id) else {
            continue;
        };
        let first_leg = &option.plan[0];
        let id = operations.next_passenger_id.max(1);
        operations.next_passenger_id = id.saturating_add(1);
        let initial_state = if option.origin_walk_s <= 0.05 {
            PassengerState::Waiting {
                station_id: option.origin_station_id,
            }
        } else {
            PassengerState::WalkingToStation {
                station_id: option.origin_station_id,
                remaining_s: option.origin_walk_s,
                total_s: option.origin_walk_s.max(0.1),
                from_x_m: origin.x_m,
                from_y_m: origin.y_m,
                to_x_m: origin_station.x_m,
                to_y_m: origin_station.y_m,
            }
        };
        operations.passengers.push(Passenger {
            id,
            origin_building_id: origin.id,
            destination_building_id: destination.id,
            origin_x_m: origin.x_m,
            origin_y_m: origin.y_m,
            destination_x_m: destination.x_m,
            destination_y_m: destination.y_m,
            x_m: origin.x_m,
            y_m: origin.y_m,
            plan: option.plan.clone(),
            leg_index: 0,
            final_station_id: option.destination_station_id,
            destination_walk_s: option.destination_walk_s,
            state: initial_state,
            waiting_s: 0.0,
        });
        let _ = first_leg;
        generated += 1;
    }
    operations.rng = rng;
    generated
}

#[derive(Debug, Clone)]
struct LineRuntime {
    route_nodes: Vec<u32>,
    route_edges: Vec<u32>,
    stop_at_route_index: BTreeMap<usize, u32>,
    closed_loop: bool,
}

fn build_line_runtime(lines: &[TransitLine]) -> BTreeMap<u32, LineRuntime> {
    lines
        .iter()
        .filter(|line| line.valid && line.train_count > 0)
        .map(|line| {
            let stop_at_route_index = line
                .stop_route_indices
                .iter()
                .copied()
                .zip(line.stop_station_ids.iter().copied())
                .collect();
            (
                line.id,
                LineRuntime {
                    route_nodes: line.route_nodes.clone(),
                    route_edges: line.route_edges.clone(),
                    stop_at_route_index,
                    closed_loop: line.closed_loop,
                },
            )
        })
        .collect()
}

fn advance_passenger_walks(
    operations: &mut OperationsState,
    infrastructure: &InfrastructureState,
    config: &GameConfig,
    dt_s: f64,
) -> (u32, f64) {
    let mut completed = 0_u32;
    let mut remove_indices = Vec::new();
    let station_positions: BTreeMap<u32, (f64, f64)> = infrastructure
        .stations
        .iter()
        .map(|station| (station.id, (station.x_m, station.y_m)))
        .collect();
    for (index, passenger) in operations.passengers.iter_mut().enumerate() {
        match &mut passenger.state {
            PassengerState::WalkingToStation {
                station_id,
                remaining_s,
                total_s,
                from_x_m,
                from_y_m,
                to_x_m,
                to_y_m,
            } => {
                *remaining_s -= dt_s;
                let progress = 1.0 - (*remaining_s / total_s.max(0.1)).clamp(0.0, 1.0);
                let start_x = *from_x_m;
                let end_x = *to_x_m;
                passenger.x_m = start_x + (end_x - start_x) * progress;
                let start_y = *from_y_m;
                let end_y = *to_y_m;
                passenger.y_m = start_y + (end_y - start_y) * progress;
                if *remaining_s <= 0.0 {
                    let station = *station_id;
                    if let Some(&(x_m, y_m)) = station_positions.get(&station) {
                        passenger.x_m = x_m;
                        passenger.y_m = y_m;
                    }
                    passenger.waiting_s = 0.0;
                    passenger.state = PassengerState::Waiting {
                        station_id: station,
                    };
                }
            }
            PassengerState::Waiting { .. } => {
                passenger.waiting_s += dt_s;
            }
            PassengerState::Transferring {
                station_id,
                remaining_s,
                ..
            } => {
                passenger.waiting_s += dt_s;
                *remaining_s -= dt_s;
                if let Some(&(x_m, y_m)) = station_positions.get(station_id) {
                    passenger.x_m = x_m;
                    passenger.y_m = y_m;
                }
                if *remaining_s <= 0.0 {
                    passenger.state = PassengerState::Waiting {
                        station_id: *station_id,
                    };
                }
            }
            PassengerState::WalkingToDestination {
                remaining_s,
                total_s,
                from_x_m,
                from_y_m,
                to_x_m,
                to_y_m,
            } => {
                *remaining_s -= dt_s;
                let progress = 1.0 - (*remaining_s / total_s.max(0.1)).clamp(0.0, 1.0);
                let start_x = *from_x_m;
                let end_x = *to_x_m;
                passenger.x_m = start_x + (end_x - start_x) * progress;
                let start_y = *from_y_m;
                let end_y = *to_y_m;
                passenger.y_m = start_y + (end_y - start_y) * progress;
                if *remaining_s <= 0.0 {
                    operations.completed_trips = operations.completed_trips.saturating_add(1);
                    operations.total_wait_seconds += passenger.waiting_s;
                    completed += 1;
                    remove_indices.push(index);
                }
            }
            PassengerState::OnTrain { .. } => {}
        }
    }
    if !remove_indices.is_empty() {
        let mut removals = remove_indices.into_iter().peekable();
        let mut index = 0_usize;
        operations.passengers.retain(|_| {
            let remove = removals.peek().is_some_and(|&next| next == index);
            if remove {
                removals.next();
            }
            index += 1;
            !remove
        });
    }
    let revenue = completed as f64 * config.economy.fare;
    let _ = config;
    (completed, revenue)
}

struct TrainStopIndex<'a> {
    infrastructure: &'a InfrastructureState,
    passenger_index: &'a [u32],
    waiting_by_station: &'a BTreeMap<u32, Vec<usize>>,
    station_positions: &'a BTreeMap<u32, (f64, f64)>,
}

fn advance_trains(
    operations: &mut OperationsState,
    infrastructure: &InfrastructureState,
    config: &GameConfig,
    dt_s: f64,
) {
    let runtime = build_line_runtime(&operations.lines);
    if operations.trains.is_empty() {
        return;
    }
    let node_points: BTreeMap<u32, (f64, f64)> = infrastructure
        .nodes
        .iter()
        .map(|node| (node.id, (node.x_m, node.y_m)))
        .collect();
    let edge_by_id: BTreeMap<u32, &TrackEdge> = infrastructure
        .edges
        .iter()
        .map(|edge| (edge.id, edge))
        .collect();
    let station_positions: BTreeMap<u32, (f64, f64)> = infrastructure
        .stations
        .iter()
        .map(|station| (station.id, (station.x_m, station.y_m)))
        .collect();
    let mut edge_occupancy: BTreeMap<u32, u32> = BTreeMap::new();
    for train in &operations.trains {
        if let Some(edge_id) = train.current_edge_id {
            *edge_occupancy.entry(edge_id).or_insert(0) += 1;
        }
    }
    let operations_ref = &mut *operations;
    let OperationsState {
        trains, passengers, ..
    } = operations_ref;
    let max_passenger_id = passengers
        .iter()
        .map(|passenger| passenger.id)
        .max()
        .unwrap_or(0) as usize;
    let mut passenger_index = vec![u32::MAX; max_passenger_id.saturating_add(1)];
    let mut waiting_by_station: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (index, passenger) in passengers.iter().enumerate() {
        passenger_index[passenger.id as usize] = index as u32;
        if let PassengerState::Waiting { station_id } = passenger.state {
            waiting_by_station
                .entry(station_id)
                .or_default()
                .push(index);
        }
    }
    let stop_index = TrainStopIndex {
        infrastructure,
        passenger_index: &passenger_index,
        waiting_by_station: &waiting_by_station,
        station_positions: &station_positions,
    };

    for train_slot in trains.iter_mut() {
        let Some(line) = runtime.get(&train_slot.line_id) else {
            continue;
        };
        let mut train = train_slot.clone();
        if train.dwell_remaining_s > 0.0 {
            if train.pending_stop_processing {
                if let Some(station_id) = line.stop_at_route_index.get(&train.at_node_index) {
                    train.dwell_remaining_s =
                        process_train_stop(&mut train, *station_id, line, passengers, &stop_index);
                    train.pending_stop_processing = false;
                }
            }
            train.dwell_remaining_s -= dt_s;
            if train.dwell_remaining_s <= 0.0 {
                train.dwell_remaining_s = 0.0;
            }
        }

        if train.dwell_remaining_s <= 0.0
            && train.current_edge_id.is_none()
            && !try_depart_train(&mut train, line, &mut edge_occupancy)
        {
            *train_slot = train;
            continue;
        }

        if let Some(edge_id) = train.current_edge_id {
            if let Some(edge) = edge_by_id.get(&edge_id).copied() {
                let remaining = (edge.length_m - train.progress_m).max(0.0);
                let next_is_stop = line.stop_at_route_index.contains_key(&train.to_index);
                let target_speed = if next_is_stop {
                    (2.0 * TRAIN_ACCELERATION_MPS2 * remaining.max(0.1)).sqrt()
                } else {
                    train.max_speed_mps
                }
                .min(train.max_speed_mps);
                if train.speed_mps < target_speed {
                    train.speed_mps =
                        (train.speed_mps + TRAIN_ACCELERATION_MPS2 * dt_s).min(target_speed);
                } else {
                    train.speed_mps =
                        (train.speed_mps - TRAIN_ACCELERATION_MPS2 * dt_s).max(target_speed);
                }
                train.progress_m += train.speed_mps * dt_s;
                if train.progress_m >= edge.length_m {
                    train.progress_m = edge.length_m;
                    let arrived_index = train.to_index;
                    train.at_node_index = arrived_index;
                    train.from_index = arrived_index;
                    train.to_index = arrived_index;
                    train.current_edge_id = None;
                    if let Some(count) = edge_occupancy.get_mut(&edge_id) {
                        *count = count.saturating_sub(1);
                    }
                    train.speed_mps = 0.0;
                    if let Some(station_id) = line.stop_at_route_index.get(&arrived_index) {
                        if let Some(&(x_m, y_m)) = station_positions.get(station_id) {
                            train.x_m = x_m;
                            train.y_m = y_m;
                        }
                        train.pending_stop_processing = true;
                        train.dwell_remaining_s = 0.2;
                    }
                } else {
                    let from_index = train.from_index;
                    let to_index = train.to_index;
                    update_train_position(
                        &mut train,
                        edge,
                        from_index,
                        to_index,
                        line,
                        &node_points,
                    );
                }
            }
        }
        for passenger_id in &train.passenger_ids {
            let Some(&index) = passenger_index.get(*passenger_id as usize) else {
                continue;
            };
            if index == u32::MAX {
                continue;
            }
            let passenger = &mut passengers[index as usize];
            passenger.x_m = train.x_m;
            passenger.y_m = train.y_m;
        }
        *train_slot = train;
    }
    let _ = config;
}

fn try_depart_train(
    train: &mut Train,
    line: &LineRuntime,
    occupancy: &mut BTreeMap<u32, u32>,
) -> bool {
    if line.route_nodes.len() < 2 || line.route_edges.is_empty() {
        return false;
    }
    let count = line.route_nodes.len();
    let next_index;
    let edge_index;
    if line.closed_loop {
        if line.route_edges.len() < count {
            return false;
        }
        next_index = (train.at_node_index + 1) % count;
        edge_index = train.at_node_index;
    } else if train.direction >= 0 {
        if train.at_node_index + 1 < count {
            next_index = train.at_node_index + 1;
            edge_index = train.at_node_index;
        } else {
            train.direction = -1;
            if train.at_node_index == 0 {
                return false;
            }
            next_index = train.at_node_index - 1;
            edge_index = train.at_node_index - 1;
        }
    } else if train.at_node_index > 0 {
        next_index = train.at_node_index - 1;
        edge_index = train.at_node_index - 1;
    } else {
        train.direction = 1;
        if count < 2 {
            return false;
        }
        next_index = 1;
        edge_index = 0;
    }
    if next_index == train.at_node_index {
        return false;
    }
    let Some(&edge_id) = line.route_edges.get(edge_index) else {
        return false;
    };
    if occupancy.get(&edge_id).copied().unwrap_or(0) > 0 {
        train.blocked = true;
        return false;
    }
    train.blocked = false;
    train.from_index = train.at_node_index;
    train.to_index = next_index;
    train.current_edge_id = Some(edge_id);
    train.progress_m = 0.0;
    train.speed_mps = 0.0;
    *occupancy.entry(edge_id).or_insert(0) += 1;
    true
}

fn update_train_position(
    train: &mut Train,
    edge: &TrackEdge,
    from_index: usize,
    to_index: usize,
    line: &LineRuntime,
    node_points: &BTreeMap<u32, (f64, f64)>,
) {
    let (Some(from_node_id), Some(to_node_id)) = (
        line.route_nodes.get(from_index),
        line.route_nodes.get(to_index),
    ) else {
        return;
    };
    let Some(&(from_x, from_y)) = node_points.get(from_node_id) else {
        return;
    };
    let Some(&(to_x, to_y)) = node_points.get(to_node_id) else {
        return;
    };
    let p0 = crate::infrastructure::Point::new(from_x, from_y);
    let p3 = crate::infrastructure::Point::new(to_x, to_y);
    let ratio = (train.progress_m / edge.length_m.max(1.0)).clamp(0.0, 1.0);
    let (t, reverse) = if edge.from_node_id == *from_node_id && edge.to_node_id == *to_node_id {
        (ratio, false)
    } else {
        (1.0 - ratio, true)
    };
    let point = cubic_point(p0, edge.control1, edge.control2, p3, t);
    let (derivative, _) = cubic_derivatives(p0, edge.control1, edge.control2, p3, t);
    let derivative = if reverse {
        derivative.scale(-1.0)
    } else {
        derivative
    };
    train.x_m = point.x;
    train.y_m = point.y;
    if derivative.length() > 1e-6 {
        train.heading_rad = derivative.y.atan2(derivative.x);
    }
}

fn process_train_stop(
    train: &mut Train,
    station_id: u32,
    _line: &LineRuntime,
    passengers: &mut [Passenger],
    stop_index: &TrainStopIndex<'_>,
) -> f64 {
    let (station_x, station_y) = stop_index
        .station_positions
        .get(&station_id)
        .copied()
        .unwrap_or((train.x_m, train.y_m));
    let mut remaining_onboard = Vec::with_capacity(train.passenger_ids.len());
    let mut alighted = 0_u32;
    let current_line = train.line_id;
    for passenger_id in train.passenger_ids.drain(..) {
        let Some(&index) = stop_index.passenger_index.get(passenger_id as usize) else {
            continue;
        };
        if index == u32::MAX {
            continue;
        }
        let passenger = &mut passengers[index as usize];
        let Some(leg) = passenger.plan.get(passenger.leg_index) else {
            continue;
        };
        if leg.alight_station_id != station_id {
            remaining_onboard.push(passenger_id);
            continue;
        }
        passenger.x_m = station_x;
        passenger.y_m = station_y;
        if let Some(next_leg) = passenger.plan.get(passenger.leg_index + 1) {
            let transfer_s = platform_transfer_time(
                stop_index.infrastructure,
                station_id,
                current_line,
                next_leg.line_id,
            );
            passenger.leg_index += 1;
            passenger.state = PassengerState::Transferring {
                station_id,
                remaining_s: transfer_s,
                total_s: transfer_s.max(0.1),
            };
        } else {
            let walk_s = passenger.destination_walk_s;
            passenger.state = PassengerState::WalkingToDestination {
                remaining_s: walk_s,
                total_s: walk_s.max(0.1),
                from_x_m: station_x,
                from_y_m: station_y,
                to_x_m: passenger.destination_x_m,
                to_y_m: passenger.destination_y_m,
            };
        }
        alighted += 1;
    }
    train.passenger_ids = remaining_onboard;

    let available = train
        .capacity
        .saturating_sub(train.passenger_ids.len() as u32);
    let mut boarded = 0_u32;
    if available > 0 {
        if let Some(waiting_indices) = stop_index.waiting_by_station.get(&station_id) {
            for &index in waiting_indices {
                if boarded >= available {
                    break;
                }
                let passenger = &mut passengers[index];
                let PassengerState::Waiting {
                    station_id: waiting_station,
                } = passenger.state
                else {
                    continue;
                };
                if waiting_station != station_id {
                    continue;
                }
                let Some(leg) = passenger.plan.get(passenger.leg_index) else {
                    continue;
                };
                if leg.line_id != train.line_id || leg.board_station_id != station_id {
                    continue;
                }
                passenger.state = PassengerState::OnTrain { train_id: train.id };
                passenger.x_m = train.x_m;
                passenger.y_m = train.y_m;
                train.passenger_ids.push(passenger.id);
                boarded += 1;
            }
        }
    }
    (STOP_DWELL_BASE_S + (alighted + boarded) as f64 * STOP_DWELL_PER_PASSENGER_S).min(18.0)
}

pub fn step_operations(
    operations: &mut OperationsState,
    city: &CityState,
    infrastructure: &InfrastructureState,
    config: &GameConfig,
    world: &World,
    dt_s: f64,
    elapsed_ms: u64,
) -> OperationReport {
    operations.sim_time_s += dt_s.max(0.0);
    let new_passengers =
        generate_demand(operations, city, infrastructure, config, world, elapsed_ms);
    let (completed_trips, fare_revenue) =
        advance_passenger_walks(operations, infrastructure, config, dt_s.max(0.0));
    advance_trains(operations, infrastructure, config, dt_s.max(0.0));
    let average_wait_seconds = if operations.completed_trips > 0 {
        operations.total_wait_seconds / operations.completed_trips as f64
    } else {
        0.0
    };
    OperationReport {
        completed_trips,
        new_passengers,
        fare_revenue,
        average_wait_seconds,
        active_passengers: operations.passengers.len() as u32,
        trains: operations.trains.len() as u32,
        lines: operations.lines.len() as u32,
    }
}

fn passenger_snapshot(passenger: &Passenger) -> PassengerSnapshot {
    let (kind, station_id) = match &passenger.state {
        PassengerState::WalkingToStation { .. } => ("walkingToStation", None),
        PassengerState::Waiting { station_id } => ("waiting", Some(*station_id)),
        PassengerState::OnTrain { .. } => ("onTrain", None),
        PassengerState::Transferring { station_id, .. } => ("transferring", Some(*station_id)),
        PassengerState::WalkingToDestination { .. } => ("walkingToDestination", None),
    };
    PassengerSnapshot {
        id: passenger.id,
        x_m: passenger.x_m,
        y_m: passenger.y_m,
        state: PassengerStateSnapshot { kind, station_id },
    }
}

pub fn passengers_for_snapshot(operations: &OperationsState) -> Vec<PassengerSnapshot> {
    let total = operations.passengers.len();
    if total <= MAX_RENDERED_PASSENGERS {
        return operations
            .passengers
            .iter()
            .map(passenger_snapshot)
            .collect();
    }
    // 仅限制前端绘制样本，不限制模拟中的真实乘客数量；均匀抽样避免只看到早期乘客。
    (0..MAX_RENDERED_PASSENGERS)
        .map(|index| {
            passenger_snapshot(&operations.passengers[index * total / MAX_RENDERED_PASSENGERS])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::{LinePlatformAssignment, Station, StationForm};

    fn station(
        id: u32,
        template_id: &str,
        groups: Vec<crate::config::PlatformGroupSpec>,
        tracks: u8,
        assignments: &[(u32, u8)],
    ) -> Station {
        Station {
            id,
            node_id: id,
            name: format!("站 {id}"),
            form: StationForm::Ground,
            template_id: template_id.to_owned(),
            platform_length_cars: 8,
            line_capacity: 6,
            x_m: 0.0,
            y_m: 0.0,
            platform_groups: groups,
            total_tracks: tracks,
            terminal: false,
            assigned_lines: assignments
                .iter()
                .map(|&(line_id, track)| LinePlatformAssignment { line_id, track })
                .collect(),
        }
    }

    #[test]
    fn composition_uses_eight_a_style_names() {
        assert_eq!(TrainComposition::parse("8A").unwrap().label(), "8A");
        assert_eq!(TrainComposition::parse("6B").unwrap().label(), "6B");
        assert_eq!(TrainComposition::parse("4A").unwrap().cars, 4);
        assert!(TrainComposition::parse("A8").is_err());
        assert!(TrainComposition::parse("5A").is_err());
    }

    #[test]
    fn one_way_edges_affect_route_search() {
        use crate::infrastructure::{Point, StructureMode, TrackEdge};
        let mut infrastructure = InfrastructureState::default();
        let a = infrastructure.create_free_node(0.0, 0.0, Some(0.0));
        let b = infrastructure.create_free_node(1_000.0, 0.0, Some(0.0));
        let c = infrastructure.create_free_node(2_000.0, 0.0, Some(0.0));
        for (id, from, to) in [(1, a, b), (2, b, c)] {
            infrastructure.edges.push(TrackEdge {
                id,
                from_node_id: from,
                to_node_id: to,
                requested_mode: StructureMode::Ground,
                resolved_mode: StructureMode::Ground,
                control1: Point::new(500.0, 0.0),
                control2: Point::new(1_500.0, 0.0),
                length_m: 1_000.0,
                cost: 1.0,
                pier_count: 0,
                piers: Vec::new(),
                direction: EdgeDirection::Forward,
                priority: 0,
            });
        }
        let adjacency = build_adjacency(&infrastructure);
        assert!(find_node_path(&adjacency, a, c).is_some());
        assert!(find_node_path(&adjacency, c, a).is_none());
    }

    #[test]
    fn passenger_state_survives_bincode_and_keeps_json_tag() {
        let states = [
            (
                PassengerState::WalkingToStation {
                    station_id: 9,
                    remaining_s: 1.5,
                    total_s: 3.0,
                    from_x_m: 10.0,
                    from_y_m: 20.0,
                    to_x_m: 30.0,
                    to_y_m: 40.0,
                },
                "walkingToStation",
            ),
            (PassengerState::Waiting { station_id: 42 }, "waiting"),
            (PassengerState::OnTrain { train_id: 7 }, "onTrain"),
            (
                PassengerState::Transferring {
                    station_id: 3,
                    remaining_s: 1.0,
                    total_s: 2.0,
                },
                "transferring",
            ),
            (
                PassengerState::WalkingToDestination {
                    remaining_s: 2.5,
                    total_s: 4.0,
                    from_x_m: 11.0,
                    from_y_m: 21.0,
                    to_x_m: 31.0,
                    to_y_m: 41.0,
                },
                "walkingToDestination",
            ),
        ];
        for (state, tag) in states {
            let bytes = bincode::serialize(&state).unwrap();
            let restored: PassengerState = bincode::deserialize(&bytes).unwrap();
            assert_eq!(format!("{restored:?}"), format!("{state:?}"));
            let json = serde_json::to_value(&state).unwrap();
            assert_eq!(json["type"], tag);
        }
    }

    #[test]
    fn first_128_line_colours_are_unique_and_repairs_duplicates() {
        let mut operations = OperationsState::default();
        for _ in 0..128 {
            operations.create_line("", "");
        }
        let unique: std::collections::BTreeSet<_> = operations
            .lines
            .iter()
            .map(|line| line.color.clone())
            .collect();
        assert_eq!(unique.len(), 128);

        assert_eq!(operations.lines[0].color, "#b85f51");

        operations.lines[1].color = operations.lines[0].color.clone();
        operations.ensure_unique_line_colours();
        let repaired: std::collections::BTreeSet<_> = operations
            .lines
            .iter()
            .map(|line| line.color.clone())
            .collect();
        assert_eq!(repaired.len(), 128);

        operations.lines[0].color = "#e2553f".to_owned();
        operations.ensure_unique_line_colours();
        assert_ne!(operations.lines[0].color, "#e2553f");
        let migrated: std::collections::BTreeSet<_> = operations
            .lines
            .iter()
            .map(|line| line.color.clone())
            .collect();
        assert_eq!(migrated.len(), 128);
    }

    #[test]
    fn platform_transfer_time_depends_on_actual_track_group() {
        let config = GameConfig::load_embedded().unwrap();
        let island = &config.station_templates["island2"];
        let side = &config.station_templates["side2"];
        let stacked = &config.station_templates["stackedIsland4"];
        let mut infrastructure = InfrastructureState::default();
        infrastructure.stations.push(station(
            1,
            "island2",
            island.groups.clone(),
            island.tracks,
            &[(10, 0), (11, 1)],
        ));
        infrastructure.stations.push(station(
            2,
            "side2",
            side.groups.clone(),
            side.tracks,
            &[(10, 0), (11, 1)],
        ));
        infrastructure.stations.push(station(
            3,
            "stackedIsland4",
            stacked.groups.clone(),
            stacked.tracks,
            &[(10, 0), (11, 2)],
        ));
        assert_eq!(platform_transfer_time(&infrastructure, 1, 10, 11), 8.0);
        assert_eq!(platform_transfer_time(&infrastructure, 2, 10, 11), 75.0);
        assert_eq!(platform_transfer_time(&infrastructure, 3, 10, 11), 135.0);
    }
}

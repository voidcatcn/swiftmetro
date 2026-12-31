use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::city::BlockedArea;
use crate::config::{GameConfig, PlatformGroupSpec, StationTemplateSpec};
use crate::world::{SurfaceKind, WaterKind, World, NO_LAYER};

pub const MIN_CURVE_RADIUS_M: f64 = 72.0;
pub const MIN_NODE_SPACING_M: f64 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StructureMode {
    Auto,
    Ground,
    Elevated,
    Tunnel,
}

impl StructureMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "ground" => Some(Self::Ground),
            "elevated" => Some(Self::Elevated),
            "tunnel" => Some(Self::Tunnel),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ground => "ground",
            Self::Elevated => "elevated",
            Self::Tunnel => "tunnel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StationForm {
    Ground,
    Elevated,
    Underground,
}

impl StationForm {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ground" => Some(Self::Ground),
            "elevated" => Some(Self::Elevated),
            "underground" => Some(Self::Underground),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ground => "ground",
            Self::Elevated => "elevated",
            Self::Underground => "underground",
        }
    }

    pub fn required_structure_mode(self) -> StructureMode {
        match self {
            Self::Ground => StructureMode::Ground,
            Self::Elevated => StructureMode::Elevated,
            Self::Underground => StructureMode::Tunnel,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn minus(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    pub fn plus(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    pub fn scale(self, amount: f64) -> Self {
        Self::new(self.x * amount, self.y * amount)
    }

    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn distance(self, other: Self) -> f64 {
        self.minus(other).length()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackNode {
    pub id: u32,
    pub x_m: f64,
    pub y_m: f64,
    pub heading_rad: Option<f64>,
    pub station_id: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EdgeDirection {
    Bidirectional,
    Forward,
    Backward,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackEdge {
    pub id: u32,
    pub from_node_id: u32,
    pub to_node_id: u32,
    pub requested_mode: StructureMode,
    pub resolved_mode: StructureMode,
    pub control1: Point,
    pub control2: Point,
    pub length_m: f64,
    pub cost: f64,
    pub pier_count: u32,
    pub piers: Vec<Point>,
    pub direction: EdgeDirection,
    pub priority: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Station {
    pub id: u32,
    pub node_id: u32,
    pub name: String,
    pub form: StationForm,
    pub template_id: String,
    pub platform_length_cars: u8,
    pub line_capacity: u8,
    pub x_m: f64,
    pub y_m: f64,
    pub platform_groups: Vec<PlatformGroupSpec>,
    pub total_tracks: u8,
    pub terminal: bool,
    pub assigned_lines: Vec<LinePlatformAssignment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinePlatformAssignment {
    pub line_id: u32,
    pub track: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfrastructureState {
    pub nodes: Vec<TrackNode>,
    pub edges: Vec<TrackEdge>,
    pub stations: Vec<Station>,
    next_node_id: u32,
    next_edge_id: u32,
    next_station_id: u32,
}

#[derive(Debug, Clone)]
pub struct TrackEngineeringPlan {
    pub from_node_id: u32,
    pub target_node_id: Option<u32>,
    pub requested_mode: StructureMode,
    pub resolved_mode: Option<StructureMode>,
    pub from: Point,
    pub to: Point,
    pub control1: Point,
    pub control2: Point,
    pub length_m: f64,
    pub start_heading_rad: f64,
    pub end_heading_rad: f64,
    pub valid: bool,
    pub reason: Option<String>,
    pub engineering_cost: f64,
    pub demolition_areas: Vec<BlockedArea>,
    pub pier_count: u32,
    pub piers: Vec<Point>,
    pub tunnel_layer: Option<u8>,
    pub allowed_modes: Vec<StructureMode>,
}

#[derive(Debug, Clone)]
pub struct TrackPlanRequest {
    pub from_node_id: u32,
    pub target_x_m: f64,
    pub target_y_m: f64,
    pub target_node_id: Option<u32>,
    pub requested_mode: StructureMode,
    pub start_heading_override_rad: Option<f64>,
    pub end_heading_override_rad: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct StationPlanRequest {
    pub name: String,
    pub x_m: f64,
    pub y_m: f64,
    pub form: StationForm,
    pub template_id: String,
    pub platform_length_cars: u8,
    pub line_capacity: u8,
}

#[derive(Debug, Clone, Copy)]
struct CurveGeometry {
    p0: Point,
    c1: Point,
    c2: Point,
    p3: Point,
    length_m: f64,
}

#[derive(Debug, Clone)]
pub struct StationEngineeringPlan {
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
    pub footprint: BlockedArea,
    pub platform_groups: Vec<PlatformGroupSpec>,
    pub total_tracks: u8,
    pub terminal: bool,
}

impl InfrastructureState {
    pub fn node(&self, id: u32) -> Option<&TrackNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn station(&self, id: u32) -> Option<&Station> {
        self.stations.iter().find(|station| station.id == id)
    }

    pub fn station_mut(&mut self, id: u32) -> Option<&mut Station> {
        self.stations.iter_mut().find(|station| station.id == id)
    }

    pub fn station_at_node(&self, node_id: u32) -> Option<&Station> {
        self.stations
            .iter()
            .find(|station| station.node_id == node_id)
    }

    pub fn edge(&self, id: u32) -> Option<&TrackEdge> {
        self.edges.iter().find(|edge| edge.id == id)
    }

    pub fn node_degree(&self, node_id: u32) -> usize {
        self.edges
            .iter()
            .filter(|edge| edge.from_node_id == node_id || edge.to_node_id == node_id)
            .count()
    }

    pub fn create_free_node(&mut self, x_m: f64, y_m: f64, heading_rad: Option<f64>) -> u32 {
        let id = self.next_node_id.max(1);
        self.next_node_id = id.saturating_add(1);
        self.nodes.push(TrackNode {
            id,
            x_m,
            y_m,
            heading_rad,
            station_id: None,
        });
        id
    }

    pub fn create_station(&mut self, plan: &StationEngineeringPlan, game_day: u64) -> (u32, u32) {
        let node_id = self.next_node_id.max(1);
        self.next_node_id = node_id.saturating_add(1);
        let station_id = self.next_station_id.max(1);
        self.next_station_id = station_id.saturating_add(1);
        let name = if plan.name.trim().is_empty() {
            format!("站 {station_id}")
        } else {
            plan.name.trim().to_owned()
        };
        self.nodes.push(TrackNode {
            id: node_id,
            x_m: plan.x_m,
            y_m: plan.y_m,
            heading_rad: None,
            station_id: Some(station_id),
        });
        self.stations.push(Station {
            id: station_id,
            node_id,
            name,
            form: plan.form,
            template_id: plan.template_id.clone(),
            platform_length_cars: plan.platform_length_cars,
            line_capacity: plan.line_capacity,
            x_m: plan.x_m,
            y_m: plan.y_m,
            platform_groups: plan.platform_groups.clone(),
            total_tracks: plan.total_tracks,
            terminal: plan.terminal,
            assigned_lines: Vec::new(),
        });
        let _ = game_day;
        (station_id, node_id)
    }

    pub fn commit_edge(
        &mut self,
        plan: &TrackEngineeringPlan,
        target_node_id: u32,
        cost: f64,
    ) -> TrackEdge {
        let id = self.next_edge_id.max(1);
        self.next_edge_id = id.saturating_add(1);
        let resolved_mode = plan.resolved_mode.unwrap_or(StructureMode::Ground);
        let edge = TrackEdge {
            id,
            from_node_id: plan.from_node_id,
            to_node_id: target_node_id,
            requested_mode: plan.requested_mode,
            resolved_mode,
            control1: plan.control1,
            control2: plan.control2,
            length_m: plan.length_m,
            cost,
            pier_count: plan.pier_count,
            piers: plan.piers.clone(),
            direction: EdgeDirection::Bidirectional,
            priority: 0,
        };
        self.edges.push(edge.clone());
        edge
    }

    pub fn set_node_heading(&mut self, node_id: u32, heading_rad: f64) -> bool {
        if let Some(node) = self.nodes.iter_mut().find(|node| node.id == node_id) {
            node.heading_rad = Some(heading_rad);
            true
        } else {
            false
        }
    }

    pub fn set_edge_direction(&mut self, edge_id: u32, direction: EdgeDirection) -> bool {
        if let Some(edge) = self.edges.iter_mut().find(|edge| edge.id == edge_id) {
            edge.direction = direction;
            true
        } else {
            false
        }
    }

    pub fn set_edge_priority(&mut self, edge_id: u32, priority: u8) -> bool {
        if let Some(edge) = self.edges.iter_mut().find(|edge| edge.id == edge_id) {
            edge.priority = priority.min(5);
            true
        } else {
            false
        }
    }

    pub fn remove_edge(&mut self, edge_id: u32) -> Option<TrackEdge> {
        let index = self.edges.iter().position(|edge| edge.id == edge_id)?;
        Some(self.edges.remove(index))
    }

    pub fn remove_node(&mut self, node_id: u32) -> Option<TrackNode> {
        let index = self.nodes.iter().position(|node| node.id == node_id)?;
        Some(self.nodes.remove(index))
    }

    pub fn remove_station(&mut self, station_id: u32) -> Option<Station> {
        let index = self
            .stations
            .iter()
            .position(|station| station.id == station_id)?;
        Some(self.stations.remove(index))
    }

    pub fn reassign_station_tracks(&mut self, station_id: u32) {
        let Some(station) = self.station_mut(station_id) else {
            return;
        };
        let line_ids: Vec<u32> = station
            .assigned_lines
            .iter()
            .map(|assignment| assignment.line_id)
            .collect();
        station.assigned_lines.clear();
        let track_count = station.total_tracks.max(1);
        for line_id in line_ids {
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
                line_id,
                track: best_track,
            });
        }
    }

    pub fn prune_free_nodes(&mut self) -> Vec<u32> {
        let used_nodes: std::collections::BTreeSet<u32> = self
            .edges
            .iter()
            .flat_map(|edge| [edge.from_node_id, edge.to_node_id])
            .collect();
        let mut removed = Vec::new();
        self.nodes.retain(|node| {
            let keep = node.station_id.is_some() || used_nodes.contains(&node.id);
            if !keep {
                removed.push(node.id);
            }
            keep
        });
        removed
    }
}

pub fn cubic_point(p0: Point, c1: Point, c2: Point, p3: Point, t: f64) -> Point {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    Point::new(
        p0.x * a + c1.x * b + c2.x * c + p3.x * d,
        p0.y * a + c1.y * b + c2.y * c + p3.y * d,
    )
}

pub fn cubic_derivatives(p0: Point, c1: Point, c2: Point, p3: Point, t: f64) -> (Point, Point) {
    let u = 1.0 - t;
    let d1 = c1
        .minus(p0)
        .scale(3.0 * u * u)
        .plus(c2.minus(c1).scale(6.0 * u * t))
        .plus(p3.minus(c2).scale(3.0 * t * t));
    let d2 = p0
        .scale(6.0 * u)
        .plus(c1.scale(18.0 * t - 12.0))
        .plus(c2.scale(6.0 - 18.0 * t))
        .plus(p3.scale(6.0 * t));
    (d1, d2)
}

pub fn cubic_length(p0: Point, c1: Point, c2: Point, p3: Point) -> f64 {
    let mut length = 0.0;
    let mut previous = p0;
    for step in 1..=64 {
        let point = cubic_point(p0, c1, c2, p3, step as f64 / 64.0);
        length += point.distance(previous);
        previous = point;
    }
    length
}

pub fn max_curvature(p0: Point, c1: Point, c2: Point, p3: Point) -> f64 {
    let mut max_value = 0.0_f64;
    for step in 2..=62 {
        let t = step as f64 / 64.0;
        let (d1, d2) = cubic_derivatives(p0, c1, c2, p3, t);
        let speed = d1.length();
        if speed < 1e-6 {
            continue;
        }
        let cross = (d1.x * d2.y - d1.y * d2.x).abs();
        max_value = max_value.max(cross / speed.powi(3));
    }
    max_value
}

pub fn sample_control_curve(
    p0: Point,
    c1: Point,
    c2: Point,
    p3: Point,
    length_m: f64,
    max_step_m: f64,
) -> Vec<Point> {
    let count = ((length_m / max_step_m.max(10.0)).ceil() as usize).clamp(8, 512);
    (0..=count)
        .map(|index| cubic_point(p0, c1, c2, p3, index as f64 / count as f64))
        .collect()
}

fn heading_between(from: Point, to: Point) -> f64 {
    (to.y - from.y).atan2(to.x - from.x)
}

fn heading_vector(angle: f64) -> Point {
    Point::new(angle.cos(), angle.sin())
}

fn normalize_angle(angle: f64) -> f64 {
    angle.sin().atan2(angle.cos())
}

fn outward_angle_for_edge(edge: &TrackEdge, node: &TrackNode) -> Option<f64> {
    let node_point = Point::new(node.x_m, node.y_m);
    let vector = if edge.from_node_id == node.id {
        edge.control1.minus(node_point)
    } else if edge.to_node_id == node.id {
        edge.control2.minus(node_point)
    } else {
        return None;
    };
    if vector.length() <= 1e-6 {
        None
    } else {
        Some(vector.y.atan2(vector.x))
    }
}

fn occupied_outward_angles(infrastructure: &InfrastructureState, node: &TrackNode) -> Vec<f64> {
    infrastructure
        .edges
        .iter()
        .filter_map(|edge| outward_angle_for_edge(edge, node))
        .collect()
}

fn continuation_heading(infrastructure: &InfrastructureState, node: &TrackNode) -> Option<f64> {
    let occupied = occupied_outward_angles(infrastructure, node);
    if occupied.is_empty() {
        return None;
    }
    if occupied.len() == 1 {
        return Some(normalize_angle(occupied[0] + std::f64::consts::PI));
    }
    node.heading_rad
        .or_else(|| Some(normalize_angle(occupied[0] + std::f64::consts::PI)))
}

fn target_arrival_heading(
    infrastructure: &InfrastructureState,
    node: &TrackNode,
    chord_heading: f64,
) -> f64 {
    let occupied = occupied_outward_angles(infrastructure, node);
    match occupied.len() {
        0 => node.heading_rad.unwrap_or(chord_heading),
        1 => occupied[0],
        _ => node.heading_rad.unwrap_or(chord_heading),
    }
}

fn station_form_required_mode(
    infrastructure: &InfrastructureState,
    node_id: u32,
) -> Option<StructureMode> {
    infrastructure
        .station_at_node(node_id)
        .map(|station| station.form.required_structure_mode())
}

impl InfrastructureState {
    pub fn plan_track(
        &self,
        world: &World,
        config: &GameConfig,
        request: &TrackPlanRequest,
    ) -> TrackEngineeringPlan {
        let from_node_id = request.from_node_id;
        let target_x_m = request.target_x_m;
        let target_y_m = request.target_y_m;
        let target_node_id = request.target_node_id;
        let requested_mode = request.requested_mode;
        let Some(from_node) = self.node(from_node_id) else {
            return invalid_track_plan(
                from_node_id,
                requested_mode,
                "起点轨道节点不存在".to_owned(),
            );
        };
        let target_node = target_node_id.and_then(|id| self.node(id));
        if target_node_id.is_some() && target_node.is_none() {
            return invalid_track_plan(
                from_node_id,
                requested_mode,
                "终点轨道节点不存在".to_owned(),
            );
        }
        if target_node_id == Some(from_node_id) {
            return invalid_track_plan(
                from_node_id,
                requested_mode,
                "不能把节点连接到自身".to_owned(),
            );
        }
        let from = Point::new(from_node.x_m, from_node.y_m);
        let to = target_node
            .map(|node| Point::new(node.x_m, node.y_m))
            .unwrap_or_else(|| Point::new(target_x_m, target_y_m));
        if !(0.0..=world.width_m).contains(&to.x) || !(0.0..=world.width_m).contains(&to.y) {
            return invalid_track_plan(from_node_id, requested_mode, "终点超出地图范围".to_owned());
        }
        let direct_distance = from.distance(to);
        if direct_distance < MIN_NODE_SPACING_M {
            return invalid_track_plan(
                from_node_id,
                requested_mode,
                "节点间距过短，无法形成平滑曲线".to_owned(),
            );
        }

        let chord_heading = heading_between(from, to);
        let continuation = continuation_heading(self, from_node);
        let start_heading = if let Some(override_heading) = request.start_heading_override_rad {
            override_heading
        } else if let Some(base) = continuation {
            base
        } else {
            from_node.heading_rad.unwrap_or(chord_heading)
        };
        let end_heading = request.end_heading_override_rad.unwrap_or_else(|| {
            target_node
                .map(|node| target_arrival_heading(self, node, chord_heading))
                .unwrap_or(chord_heading)
        });
        let handle = direct_distance * 0.32;
        let control1 = from.plus(heading_vector(start_heading).scale(handle));
        let control2 = to.minus(heading_vector(end_heading).scale(handle));
        let length_m = cubic_length(from, control1, control2, to);
        let curvature = max_curvature(from, control1, control2, to);

        let from_required = station_form_required_mode(self, from_node_id);
        let to_required = target_node_id.and_then(|id| station_form_required_mode(self, id));
        if let (Some(from_mode), Some(to_mode)) = (from_required, to_required) {
            if from_mode != to_mode {
                return TrackEngineeringPlan {
                    from_node_id,
                    target_node_id,
                    requested_mode,
                    resolved_mode: None,
                    from,
                    to,
                    control1,
                    control2,
                    length_m,
                    start_heading_rad: start_heading,
                    end_heading_rad: end_heading,
                    valid: false,
                    reason: Some(
                        "不同站体形态之间不能直接相接，请先设置一个无站轨道过渡节点".to_owned(),
                    ),
                    engineering_cost: 0.0,
                    demolition_areas: Vec::new(),
                    pier_count: 0,
                    piers: Vec::new(),
                    tunnel_layer: None,
                    allowed_modes: Vec::new(),
                };
            }
        }
        let station_mode = from_required.or(to_required);
        if curvature > 1.0 / MIN_CURVE_RADIUS_M {
            return TrackEngineeringPlan {
                from_node_id,
                target_node_id,
                requested_mode,
                resolved_mode: None,
                from,
                to,
                control1,
                control2,
                length_m,
                start_heading_rad: start_heading,
                end_heading_rad: end_heading,
                valid: false,
                reason: Some("曲线半径小于首版最小值，请调整终点或节点方向".to_owned()),
                engineering_cost: 0.0,
                demolition_areas: Vec::new(),
                pier_count: 0,
                piers: Vec::new(),
                tunnel_layer: None,
                allowed_modes: Vec::new(),
            };
        }

        let cell_samples =
            samples_in_unique_cells(world, &from, &control1, &control2, &to, length_m);
        let has_water = cell_samples
            .iter()
            .any(|sample| world.water_at(sample.cell_x, sample.cell_y) != WaterKind::None);
        let has_mountain = cell_samples.iter().any(|sample| {
            world.surface_at(sample.cell_x, sample.cell_y) == SurfaceKind::Mountain
                || world.height_at(sample.cell_x, sample.cell_y) > 0.74
        });

        let curve = CurveGeometry {
            p0: from,
            c1: control1,
            c2: control2,
            p3: to,
            length_m,
        };
        let candidate_modes =
            candidate_modes(requested_mode, station_mode, has_water, has_mountain);
        let mut allowed_modes = Vec::new();
        let mut evaluations = Vec::new();
        for mode in [
            StructureMode::Ground,
            StructureMode::Elevated,
            StructureMode::Tunnel,
        ] {
            if station_mode.is_some_and(|required| required != mode) {
                continue;
            }
            let evaluation = evaluate_mode(world, config, mode, &curve, &cell_samples, has_water);
            if evaluation.valid {
                allowed_modes.push(mode);
            }
            evaluations.push(evaluation);
        }

        let selected = candidate_modes.iter().find_map(|mode| {
            evaluations
                .iter()
                .find(|evaluation| evaluation.mode == *mode && evaluation.valid)
                .cloned()
        });
        let fallback_reason = if requested_mode == StructureMode::Auto {
            candidate_modes
                .iter()
                .find_map(|mode| {
                    evaluations
                        .iter()
                        .find(|evaluation| evaluation.mode == *mode)
                        .map(|evaluation| evaluation.reason.clone())
                })
                .flatten()
                .unwrap_or_else(|| "当前区段没有满足规则的轨道结构方案".to_owned())
        } else {
            evaluations
                .iter()
                .find(|evaluation| evaluation.mode == requested_mode)
                .and_then(|evaluation| evaluation.reason.clone())
                .unwrap_or_else(|| "所选结构形式不可施工".to_owned())
        };

        match selected {
            Some(evaluation) => {
                let node_cost = if target_node_id.is_none() {
                    config.construction.node_cost
                } else {
                    0.0
                };
                TrackEngineeringPlan {
                    from_node_id,
                    target_node_id,
                    requested_mode,
                    resolved_mode: Some(evaluation.mode),
                    from,
                    to,
                    control1,
                    control2,
                    length_m,
                    start_heading_rad: start_heading,
                    end_heading_rad: end_heading,
                    valid: true,
                    reason: None,
                    engineering_cost: evaluation.cost + node_cost,
                    demolition_areas: evaluation.demolition_areas,
                    pier_count: evaluation.piers.len() as u32,
                    piers: evaluation.piers,
                    tunnel_layer: evaluation.tunnel_layer,
                    allowed_modes,
                }
            }
            None => TrackEngineeringPlan {
                from_node_id,
                target_node_id,
                requested_mode,
                resolved_mode: None,
                from,
                to,
                control1,
                control2,
                length_m,
                start_heading_rad: start_heading,
                end_heading_rad: end_heading,
                valid: false,
                reason: Some(fallback_reason),
                engineering_cost: 0.0,
                demolition_areas: Vec::new(),
                pier_count: 0,
                piers: Vec::new(),
                tunnel_layer: None,
                allowed_modes,
            },
        }
    }

    pub fn plan_station(
        &self,
        world: &World,
        config: &GameConfig,
        request: &StationPlanRequest,
    ) -> StationEngineeringPlan {
        let name = &request.name;
        let x_m = request.x_m;
        let y_m = request.y_m;
        let form = request.form;
        let template_id = &request.template_id;
        let platform_length_cars = request.platform_length_cars;
        let line_capacity = request.line_capacity;
        let Some(template) = config.station_templates.get(template_id) else {
            return invalid_station_plan(request, "未知车站模板".to_owned());
        };
        let mut invalid_reason = None;
        let mut valid_site = false;
        if ![4, 6, 8].contains(&platform_length_cars) {
            invalid_reason = Some("站台长度只支持 4、6、8 节".to_owned());
        } else if !(1..=12).contains(&line_capacity) {
            invalid_reason = Some("可接入线路数必须在 1 到 12 之间".to_owned());
        } else if let Some((cell_x, cell_y)) = world.world_to_cell(x_m, y_m) {
            let water = world.water_at(cell_x, cell_y);
            let idx = world.index(cell_x, cell_y);
            let surveyed = world.surveyed[idx] != 0;
            match form {
                StationForm::Ground => {
                    let mountain = world.surface_at(cell_x, cell_y) == SurfaceKind::Mountain
                        || world.height_at(cell_x, cell_y) > 0.74;
                    if water != WaterKind::None {
                        invalid_reason = Some("地面站不能建在水面".to_owned());
                    } else if mountain {
                        invalid_reason = Some("地面站需要避开险峻山体".to_owned());
                    } else {
                        valid_site = true;
                    }
                }
                StationForm::Elevated => {
                    if water != WaterKind::None {
                        invalid_reason = Some("首版高架站需落在陆地上".to_owned());
                    } else if !surveyed {
                        invalid_reason = Some("高架站的地基尚未探测".to_owned());
                    } else if world.foundation_layer[idx] == NO_LAYER {
                        invalid_reason = Some("这里没有满足要求的高架站持力层".to_owned());
                    } else {
                        valid_site = true;
                    }
                }
                StationForm::Underground => {
                    if water != WaterKind::None {
                        invalid_reason = Some("地下站不能建在水域或河床下方".to_owned());
                    } else if !surveyed {
                        invalid_reason = Some("地下站所在区域尚未探测".to_owned());
                    } else if world.tunnel_layer[idx] == NO_LAYER {
                        invalid_reason = Some("此岩体不满足地下站施工门槛".to_owned());
                    } else {
                        valid_site = true;
                    }
                }
            }
        } else {
            invalid_reason = Some("车站位置超出地图范围".to_owned());
        }

        let cost = station_cost(config, template, platform_length_cars, line_capacity);
        let footprint_radius = station_footprint_radius(template, platform_length_cars);
        StationEngineeringPlan {
            name: name.to_owned(),
            x_m,
            y_m,
            form,
            template_id: template_id.to_owned(),
            platform_length_cars,
            line_capacity,
            valid: valid_site,
            reason: invalid_reason,
            engineering_cost: if valid_site { cost } else { 0.0 },
            footprint: BlockedArea {
                x_m,
                y_m,
                radius_m: footprint_radius,
            },
            platform_groups: template.groups.clone(),
            total_tracks: template.tracks,
            terminal: template.terminal,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CellSample {
    cell_x: usize,
    cell_y: usize,
}

#[derive(Debug, Clone)]
struct ModeEvaluation {
    mode: StructureMode,
    valid: bool,
    reason: Option<String>,
    cost: f64,
    demolition_areas: Vec<BlockedArea>,
    piers: Vec<Point>,
    tunnel_layer: Option<u8>,
}

fn invalid_track_plan(
    from_node_id: u32,
    requested_mode: StructureMode,
    reason: String,
) -> TrackEngineeringPlan {
    TrackEngineeringPlan {
        from_node_id,
        target_node_id: None,
        requested_mode,
        resolved_mode: None,
        from: Point::new(0.0, 0.0),
        to: Point::new(0.0, 0.0),
        control1: Point::new(0.0, 0.0),
        control2: Point::new(0.0, 0.0),
        length_m: 0.0,
        start_heading_rad: 0.0,
        end_heading_rad: 0.0,
        valid: false,
        reason: Some(reason),
        engineering_cost: 0.0,
        demolition_areas: Vec::new(),
        pier_count: 0,
        piers: Vec::new(),
        tunnel_layer: None,
        allowed_modes: Vec::new(),
    }
}

fn candidate_modes(
    requested: StructureMode,
    station_mode: Option<StructureMode>,
    has_water: bool,
    has_mountain: bool,
) -> Vec<StructureMode> {
    if requested != StructureMode::Auto {
        return vec![requested];
    }
    if let Some(mode) = station_mode {
        return vec![mode];
    }
    if has_water {
        vec![
            StructureMode::Elevated,
            StructureMode::Tunnel,
            StructureMode::Ground,
        ]
    } else if has_mountain {
        vec![
            StructureMode::Tunnel,
            StructureMode::Elevated,
            StructureMode::Ground,
        ]
    } else {
        vec![
            StructureMode::Ground,
            StructureMode::Elevated,
            StructureMode::Tunnel,
        ]
    }
}

fn samples_in_unique_cells(
    world: &World,
    p0: &Point,
    c1: &Point,
    c2: &Point,
    p3: &Point,
    length_m: f64,
) -> Vec<CellSample> {
    let points = sample_control_curve(*p0, *c1, *c2, *p3, length_m, world.cell_m);
    let mut seen = BTreeSet::new();
    let mut samples = Vec::new();
    for point in points {
        if let Some((cell_x, cell_y)) = world.world_to_cell(point.x, point.y) {
            if seen.insert((cell_x, cell_y)) {
                samples.push(CellSample { cell_x, cell_y });
            }
        }
    }
    samples
}

fn evaluate_mode(
    world: &World,
    config: &GameConfig,
    mode: StructureMode,
    curve: &CurveGeometry,
    cells: &[CellSample],
    has_water: bool,
) -> ModeEvaluation {
    match mode {
        StructureMode::Ground => evaluate_ground(world, config, curve.length_m, cells),
        StructureMode::Tunnel => evaluate_tunnel(world, config, curve.length_m, cells),
        StructureMode::Elevated => evaluate_elevated(world, config, curve, cells, has_water),
        StructureMode::Auto => unreachable!("自动模式在求值前应被解析为具体结构"),
    }
}

fn evaluate_ground(
    world: &World,
    config: &GameConfig,
    length_m: f64,
    cells: &[CellSample],
) -> ModeEvaluation {
    let mut hardness = 0.0;
    let mut count = 0.0;
    for sample in cells {
        if world.water_at(sample.cell_x, sample.cell_y) != WaterKind::None {
            return ModeEvaluation {
                mode: StructureMode::Ground,
                valid: false,
                reason: Some("区段跨越水面，必须改用高架或隧道".to_owned()),
                cost: 0.0,
                demolition_areas: Vec::new(),
                piers: Vec::new(),
                tunnel_layer: None,
            };
        }
        if world.surface_at(sample.cell_x, sample.cell_y) == SurfaceKind::Mountain
            || world.height_at(sample.cell_x, sample.cell_y) > 0.74
        {
            return ModeEvaluation {
                mode: StructureMode::Ground,
                valid: false,
                reason: Some("区段穿过险峻山体，必须改用隧道或高架".to_owned()),
                cost: 0.0,
                demolition_areas: Vec::new(),
                piers: Vec::new(),
                tunnel_layer: None,
            };
        }
        let idx = world.index(sample.cell_x, sample.cell_y);
        let rock = &config.geology.rocks[world.strata[idx][0] as usize];
        hardness += rock.hardness as f64;
        count += 1.0;
    }
    let average_hardness = if count > 0.0 { hardness / count } else { 0.0 };
    let cost = (length_m / 1_000.0)
        * config.construction.ground_cost_per_km
        * (1.0 + average_hardness * config.construction.ground_earthwork_multiplier);
    let demolition_areas = cells
        .iter()
        .map(|sample| {
            let (x_m, y_m) = world.cell_center_m(sample.cell_x, sample.cell_y);
            BlockedArea {
                x_m,
                y_m,
                radius_m: config.construction.track_half_width_m + world.cell_m * 0.45,
            }
        })
        .collect();
    ModeEvaluation {
        mode: StructureMode::Ground,
        valid: true,
        reason: None,
        cost,
        demolition_areas,
        piers: Vec::new(),
        tunnel_layer: None,
    }
}

fn evaluate_tunnel(
    world: &World,
    config: &GameConfig,
    length_m: f64,
    cells: &[CellSample],
) -> ModeEvaluation {
    let mut hardness = 0.0;
    let mut layers = 0.0;
    let mut count = 0.0;
    let mut worst_layer = 0_u8;
    for sample in cells {
        if world.water_at(sample.cell_x, sample.cell_y) != WaterKind::None {
            return tunnel_failure("河床与水域下方首版禁止修建隧道");
        }
        let idx = world.index(sample.cell_x, sample.cell_y);
        if world.surveyed[idx] == 0 {
            let (x_m, y_m) = world.cell_center_m(sample.cell_x, sample.cell_y);
            return tunnel_failure(&format!(
                "隧道经过未探明区域（{:.1} km, {:.1} km）",
                x_m / 1_000.0,
                y_m / 1_000.0
            ));
        }
        let layer = world.tunnel_layer[idx];
        if layer == NO_LAYER {
            let (x_m, y_m) = world.cell_center_m(sample.cell_x, sample.cell_y);
            return tunnel_failure(&format!(
                "该岩体不满足隧道门槛（{:.1} km, {:.1} km）",
                x_m / 1_000.0,
                y_m / 1_000.0
            ));
        }
        let rock = &config.geology.rocks[world.strata[idx][layer as usize] as usize];
        hardness += rock.hardness as f64;
        layers += layer as f64;
        worst_layer = worst_layer.max(layer);
        count += 1.0;
    }
    let average_hardness = if count > 0.0 { hardness / count } else { 0.0 };
    let average_layer = if count > 0.0 { layers / count } else { 1.0 };
    let cost = (length_m / 1_000.0)
        * config.construction.tunnel_cost_per_km
        * (0.80 + average_hardness * 0.95 + average_layer * 0.10);
    ModeEvaluation {
        mode: StructureMode::Tunnel,
        valid: true,
        reason: None,
        cost,
        demolition_areas: Vec::new(),
        piers: Vec::new(),
        tunnel_layer: Some(worst_layer),
    }
}

fn tunnel_failure(reason: &str) -> ModeEvaluation {
    ModeEvaluation {
        mode: StructureMode::Tunnel,
        valid: false,
        reason: Some(reason.to_owned()),
        cost: 0.0,
        demolition_areas: Vec::new(),
        piers: Vec::new(),
        tunnel_layer: None,
    }
}

fn evaluate_elevated(
    world: &World,
    config: &GameConfig,
    curve: &CurveGeometry,
    cells: &[CellSample],
    has_water: bool,
) -> ModeEvaluation {
    let length_m = curve.length_m;
    let desired_piers = desired_pier_positions(
        curve.p0,
        curve.c1,
        curve.c2,
        curve.p3,
        length_m,
        config.construction.pier_spacing_m,
    );
    let mut piers = Vec::new();
    let mut foundation_layers = 0.0;
    for desired in desired_piers {
        match find_foundation_pier(world, desired, config.construction.pier_search_radius_m) {
            Some((point, layer)) => {
                foundation_layers += layer as f64;
                piers.push(point);
            }
            None => {
                return ModeEvaluation {
                    mode: StructureMode::Elevated,
                    valid: false,
                    reason: Some(format!(
                        "桥墩位置（{:.1} km, {:.1} km）缺少已探明持力层",
                        desired.x / 1_000.0,
                        desired.y / 1_000.0
                    )),
                    cost: 0.0,
                    demolition_areas: Vec::new(),
                    piers: Vec::new(),
                    tunnel_layer: None,
                };
            }
        }
    }
    let average_layer = if piers.is_empty() {
        0.0
    } else {
        foundation_layers / piers.len() as f64
    };
    let base_cost = if has_water
        || (length_m >= config.construction.pier_spacing_m * 3.0 && piers.is_empty())
    {
        config.construction.bridge_cost_per_km
    } else {
        config.construction.elevated_cost_per_km
    };
    let cost_factor = 0.86 + average_layer * 0.12 + if has_water { 0.12 } else { 0.0 };
    let cost = (length_m / 1_000.0) * base_cost * cost_factor;
    let demolition_areas = piers
        .iter()
        .map(|point| BlockedArea {
            x_m: point.x,
            y_m: point.y,
            radius_m: config.construction.track_half_width_m + 22.0,
        })
        .collect();
    let _ = cells;
    ModeEvaluation {
        mode: StructureMode::Elevated,
        valid: true,
        reason: None,
        cost,
        demolition_areas,
        piers,
        tunnel_layer: None,
    }
}

fn desired_pier_positions(
    p0: Point,
    c1: Point,
    c2: Point,
    p3: Point,
    length_m: f64,
    spacing_m: f64,
) -> Vec<Point> {
    if length_m < spacing_m * 0.75 {
        return Vec::new();
    }
    let count = ((length_m / spacing_m).ceil() as usize).max(1);
    (0..count)
        .map(|index| {
            let t = (index as f64 + 0.5) / count as f64;
            cubic_point(p0, c1, c2, p3, t)
        })
        .collect()
}

fn find_foundation_pier(
    world: &World,
    desired: Point,
    search_radius_m: f64,
) -> Option<(Point, u8)> {
    let (base_x, base_y) = world.world_to_cell(desired.x, desired.y)?;
    let radius_cells = (search_radius_m / world.cell_m).ceil().max(1.0) as i32;
    let n = world.grid() as i32;
    let mut best: Option<(f64, Point, u8)> = None;
    for dy in -radius_cells..=radius_cells {
        for dx in -radius_cells..=radius_cells {
            let x = base_x as i32 + dx;
            let y = base_y as i32 + dy;
            if x < 0 || y < 0 || x >= n || y >= n {
                continue;
            }
            let x = x as usize;
            let y = y as usize;
            let idx = world.index(x, y);
            if world.surveyed[idx] == 0 || world.foundation_layer[idx] == NO_LAYER {
                continue;
            }
            let (x_m, y_m) = world.cell_center_m(x, y);
            let distance = (x_m - desired.x).hypot(y_m - desired.y);
            if distance > search_radius_m {
                continue;
            }
            if best
                .as_ref()
                .is_none_or(|(best_distance, _, _)| distance < *best_distance)
            {
                best = Some((distance, Point::new(x_m, y_m), world.foundation_layer[idx]));
            }
        }
    }
    best.map(|(_, point, layer)| (point, layer))
}

pub fn station_cost(
    config: &GameConfig,
    template: &StationTemplateSpec,
    platform_length_cars: u8,
    line_capacity: u8,
) -> f64 {
    config.construction.station_base_cost * template.cost_multiplier
        + config.construction.platform_car_cost * platform_length_cars as f64
        + config.construction.line_capacity_unit_cost * (line_capacity.saturating_sub(1)) as f64
}

fn station_footprint_radius(template: &StationTemplateSpec, platform_length_cars: u8) -> f64 {
    92.0 + template.tracks as f64 * 14.0 + platform_length_cars as f64 * 7.0
}

fn invalid_station_plan(request: &StationPlanRequest, reason: String) -> StationEngineeringPlan {
    StationEngineeringPlan {
        name: request.name.clone(),
        x_m: request.x_m,
        y_m: request.y_m,
        form: request.form,
        template_id: request.template_id.clone(),
        platform_length_cars: request.platform_length_cars,
        line_capacity: request.line_capacity,
        valid: false,
        reason: Some(reason),
        engineering_cost: 0.0,
        footprint: BlockedArea {
            x_m: request.x_m,
            y_m: request.y_m,
            radius_m: 130.0,
        },
        platform_groups: Vec::new(),
        total_tracks: 0,
        terminal: false,
    }
}

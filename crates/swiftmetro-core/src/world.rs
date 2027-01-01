use std::cmp::Ordering;
use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::config::{parse_hex_color, GameConfig, MapPreset, RockSpec};
use crate::noise::{fbm, ridged_fbm};
use crate::rng::{hash_unit, mix_u64};

pub const STRATA_LAYERS: usize = 4;
pub const NO_LAYER: u8 = u8::MAX;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaterKind {
    None = 0,
    Sea = 1,
    Lake = 2,
    River = 3,
}

impl WaterKind {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Sea,
            2 => Self::Lake,
            3 => Self::River,
            _ => Self::None,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SurfaceKind {
    Soil = 0,
    Sand = 1,
    ExposedRock = 2,
    Mountain = 3,
    Water = 4,
}

impl SurfaceKind {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Sand,
            2 => Self::ExposedRock,
            3 => Self::Mountain,
            4 => Self::Water,
            _ => Self::Soil,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteCandidate {
    pub id: u32,
    pub x_m: f64,
    pub y_m: f64,
    pub score: f32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct World {
    pub seed: u64,
    pub map_key: String,
    pub width_m: f64,
    pub grid_size: u32,
    pub cell_m: f64,
    pub sea_level: f32,
    pub lake_level: f32,
    pub height: Vec<u16>,
    pub water: Vec<u8>,
    pub surface: Vec<u8>,
    pub strata: Vec<[u8; STRATA_LAYERS]>,
    pub strata_stability: Vec<u8>,
    pub strata_water_risk: Vec<u8>,
    pub tunnel_layer: Vec<u8>,
    pub foundation_layer: Vec<u8>,
    pub surveyed: Vec<u8>,
    pub candidates: Vec<SiteCandidate>,
    pub settled_site: Option<u32>,
    #[serde(skip)]
    pub(crate) surveyed_count: usize,
}

impl World {
    pub fn generate(seed: u64, map_key: &str, preset: &MapPreset, config: &GameConfig) -> Self {
        let n = preset.grid_size as usize;
        let len = n * n;
        let geo = &config.geology;
        let rock_index = |id: &str| config.rock_index(id).expect("内置规则必须包含该岩石") as u8;
        let r_alluvium = rock_index("alluvium");
        let r_sand = rock_index("sand");
        let r_clay = rock_index("clay");
        let r_shale = rock_index("shale");
        let r_sandstone = rock_index("sandstone");
        let r_conglomerate = rock_index("conglomerate");
        let r_limestone = rock_index("limestone");
        let r_granite = rock_index("granite");
        let r_basalt = rock_index("basalt");

        let mut height_f = vec![0.0_f32; len];
        let coast_direction = coast_direction(seed);
        let nf = n as f32;

        for y in 0..n {
            for x in 0..n {
                let u = (x as f32 + 0.5) / nf;
                let v = (y as f32 + 0.5) / nf;
                let warp_x = fbm(seed ^ 0x00A1_1CE5, u * 1.15, v * 1.15, 3, 2.0, 0.52) * 0.22;
                let warp_y = fbm(
                    seed ^ 0x00BE_EF42,
                    u * 1.15 + 3.7,
                    v * 1.15 - 1.9,
                    3,
                    2.0,
                    0.52,
                ) * 0.22;
                let macro_n = fbm(
                    seed ^ 0x1010_2020,
                    (u + warp_x) * 1.9,
                    (v + warp_y) * 1.9,
                    5,
                    2.02,
                    0.52,
                );
                let ridge = ridged_fbm(
                    seed ^ 0x3030_4040,
                    (u + warp_x * 0.5) * 2.55,
                    (v + warp_y * 0.5) * 2.55,
                    4,
                    2.05,
                    0.52,
                );
                let detail = fbm(seed ^ 0x5050_6060, u * 9.5, v * 9.5, 4, 2.0, 0.48);
                let coast = ((u - 0.5) * coast_direction.0 + (v - 0.5) * coast_direction.1) * 0.36;
                let raw = 0.455 + macro_n * 0.235 + (ridge - 0.36) * 0.22 + detail * 0.055 + coast;
                height_f[y * n + x] = raw.clamp(0.0, 1.0);
            }
        }

        let height: Vec<u16> = height_f
            .iter()
            .map(|value| (value.clamp(0.0, 1.0) * u16::MAX as f32).round() as u16)
            .collect();

        let mut water = vec![WaterKind::None as u8; len];
        let potential_level = geo.lake_level.max(geo.sea_level);
        let low_cells: Vec<usize> = height_f
            .iter()
            .enumerate()
            .filter_map(|(idx, &h)| (h < potential_level).then_some(idx))
            .collect();
        let mut water_visited = vec![0_u8; len];
        let mut queue = VecDeque::new();

        for start in low_cells {
            if water_visited[start] != 0 {
                continue;
            }
            water_visited[start] = 1;
            queue.push_back(start);
            let mut component = Vec::new();
            let mut touches_border = false;
            while let Some(idx) = queue.pop_front() {
                component.push(idx);
                let x = idx % n;
                let y = idx / n;
                if x == 0 || y == 0 || x + 1 == n || y + 1 == n {
                    touches_border = true;
                }
                for (nx, ny) in neighbors4(x, y, n) {
                    let next = ny * n + nx;
                    if water_visited[next] == 0 && height_f[next] < potential_level {
                        water_visited[next] = 1;
                        queue.push_back(next);
                    }
                }
            }
            let kind = if touches_border {
                WaterKind::Sea as u8
            } else {
                WaterKind::Lake as u8
            };
            for idx in component {
                water[idx] = kind;
            }
        }

        // D8 drainage accumulation creates rivers that follow actual lower terrain.
        let mut flow_to = vec![usize::MAX; len];
        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                if water[idx] != WaterKind::None as u8 {
                    continue;
                }
                let current = height_f[idx];
                let mut best = usize::MAX;
                let mut best_height = current;
                for (nx, ny) in neighbors8(x, y, n) {
                    let next = ny * n + nx;
                    let nh = height_f[next];
                    if nh < best_height {
                        best_height = nh;
                        best = next;
                    }
                }
                flow_to[idx] = best;
            }
        }

        let mut order: Vec<usize> = (0..len)
            .filter(|&idx| water[idx] == WaterKind::None as u8 && flow_to[idx] != usize::MAX)
            .collect();
        order.sort_unstable_by(|&a, &b| {
            height_f[b]
                .partial_cmp(&height_f[a])
                .unwrap_or(Ordering::Equal)
        });
        let mut accumulation = vec![1_u32; len];
        for idx in order {
            let target = flow_to[idx];
            if target != usize::MAX && water[target] == WaterKind::None as u8 {
                accumulation[target] = accumulation[target].saturating_add(accumulation[idx]);
            }
        }
        let scale = (n * n) as f32 / (512.0 * 512.0);
        let river_threshold = ((geo.river_accumulation_base as f32) * scale).max(48.0) as u32;
        let mut river_cells = Vec::new();
        for y in 1..n.saturating_sub(1) {
            for x in 1..n.saturating_sub(1) {
                let idx = y * n + x;
                if water[idx] == WaterKind::None as u8
                    && accumulation[idx] >= river_threshold
                    && height_f[idx] < 0.79
                {
                    river_cells.push((x, y, accumulation[idx]));
                }
            }
        }
        for (x, y, acc) in river_cells {
            let idx = y * n + x;
            water[idx] = WaterKind::River as u8;
            if acc >= river_threshold.saturating_mul(2) {
                for (nx, ny) in neighbors4(x, y, n) {
                    let neighbor = ny * n + nx;
                    if water[neighbor] == WaterKind::None as u8
                        && height_f[neighbor] <= height_f[idx] + 0.015
                    {
                        water[neighbor] = WaterKind::River as u8;
                    }
                }
            }
        }

        let mut slope = vec![0.0_f32; len];
        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                let mut max_diff = 0.0_f32;
                for (nx, ny) in neighbors8(x, y, n) {
                    let diff = (height_f[idx] - height_f[ny * n + nx]).abs();
                    max_diff = max_diff.max(diff);
                }
                slope[idx] = max_diff;
            }
        }

        let fresh_distance = multi_source_distance(n, |idx| {
            matches!(
                WaterKind::from_u8(water[idx]),
                WaterKind::Lake | WaterKind::River
            )
        });
        let sea_distance = multi_source_distance(n, |idx| water[idx] == WaterKind::Sea as u8);

        let mut surface = vec![SurfaceKind::Soil as u8; len];
        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                let h = height_f[idx];
                let s = slope[idx];
                let water_kind = water[idx];
                surface[idx] = if water_kind != 0 {
                    SurfaceKind::Water as u8
                } else if (h < geo.sea_level + 0.043 && s < 0.034)
                    || fresh_distance[idx] <= 2
                    || ((x + y) % 2 == 0 && fresh_distance[idx] <= 4 && s < 0.022)
                {
                    SurfaceKind::Sand as u8
                } else if h > 0.735
                    || (h > 0.57
                        && ridged_fbm(
                            seed ^ 0x7777_1111,
                            x as f32 / nf * 6.5,
                            y as f32 / nf * 6.5,
                            3,
                            2.0,
                            0.5,
                        ) > 0.62
                        && s > 0.022)
                {
                    SurfaceKind::Mountain as u8
                } else if s > 0.052
                    || (h > 0.46
                        && fbm(
                            seed ^ 0x1357_9BDF,
                            x as f32 / nf * 11.5 + 2.3,
                            y as f32 / nf * 11.5 - 4.7,
                            3,
                            2.0,
                            0.5,
                        ) > 0.34)
                {
                    SurfaceKind::ExposedRock as u8
                } else {
                    SurfaceKind::Soil as u8
                };
            }
        }

        let mut strata = vec![[r_shale; STRATA_LAYERS]; len];
        let mut strata_stability = vec![0_u8; len];
        let mut strata_water_risk = vec![0_u8; len];
        let mut tunnel_layer = vec![NO_LAYER; len];
        let mut foundation_layer = vec![NO_LAYER; len];

        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                let u = x as f32 / nf;
                let v = y as f32 / nf;
                let h = height_f[idx];
                let rock_field = fbm(
                    seed ^ 0x2222_AAAA,
                    u * 4.1 + 1.7,
                    v * 4.1 - 0.3,
                    4,
                    2.0,
                    0.5,
                );
                let strata_field = fbm(
                    seed ^ 0x4444_BBBB,
                    u * 6.3 - 2.1,
                    v * 6.3 + 4.4,
                    4,
                    2.0,
                    0.5,
                );
                let volcanic = fbm(
                    seed ^ 0x6666_CCCC,
                    u * 3.1 + 8.0,
                    v * 3.1 + 1.0,
                    3,
                    2.0,
                    0.5,
                );
                let fracture = fbm(seed ^ 0x8888_DDDD, u * 11.0, v * 11.0, 4, 2.0, 0.5);
                let karst_field = fbm(
                    seed ^ 0x9999_EEEE,
                    u * 8.2 + 5.1,
                    v * 8.2 - 3.3,
                    3,
                    2.0,
                    0.5,
                );

                let bedrock = if volcanic > 0.37 && rock_field > -0.18 {
                    r_basalt
                } else if h > 0.56 || rock_field > 0.31 {
                    r_granite
                } else if strata_field > 0.30 {
                    r_limestone
                } else if strata_field > 0.04 {
                    r_sandstone
                } else if strata_field > -0.20 {
                    r_shale
                } else if strata_field > -0.38 {
                    r_conglomerate
                } else {
                    r_clay
                };

                let deep_bedrock = if volcanic > 0.12 {
                    r_basalt
                } else if rock_field > -0.12 {
                    r_granite
                } else if strata_field > -0.08 {
                    r_conglomerate
                } else {
                    r_shale
                };

                let surface_kind = SurfaceKind::from_u8(surface[idx]);
                let top = match surface_kind {
                    SurfaceKind::Water | SurfaceKind::Sand => {
                        if h < geo.sea_level + 0.07 || fresh_distance[idx] <= 14 {
                            r_alluvium
                        } else {
                            r_sand
                        }
                    }
                    SurfaceKind::Soil => {
                        if fresh_distance[idx] <= 28 && h < 0.46 {
                            r_alluvium
                        } else if strata_field < -0.28 {
                            r_clay
                        } else if h > 0.52 {
                            bedrock
                        } else {
                            r_clay
                        }
                    }
                    SurfaceKind::ExposedRock | SurfaceKind::Mountain => bedrock,
                };
                let middle_a = bedrock;
                let middle_b = if strata_field > 0.16 {
                    r_limestone
                } else if rock_field > 0.10 {
                    r_granite
                } else if strata_field > -0.12 {
                    r_conglomerate
                } else {
                    r_sandstone
                };
                strata[idx] = [top, middle_a, middle_b, deep_bedrock];

                let rock_mass = (0.79 + fracture * 0.18 - slope[idx] * 1.4).clamp(0.34, 1.0);
                let wetness = ((fresh_distance[idx] as f32 / 36.0).min(1.0) * 0.45
                    + (sea_distance[idx] as f32 / 32.0).min(1.0) * 0.35
                    + 0.20 * (geo.lake_level - h).max(0.0) / 0.12)
                    .clamp(0.0, 1.0);
                strata_stability[idx] = (rock_mass * 255.0).round() as u8;
                strata_water_risk[idx] = (wetness * 255.0).round() as u8;

                for layer in 1..=(STRATA_LAYERS - 2) {
                    let rock = &geo.rocks[strata[idx][layer] as usize];
                    if layer_feasible(
                        rock,
                        rock_mass,
                        wetness,
                        karst_field,
                        geo.min_tunnel_stability,
                        geo.max_tunnel_water,
                    ) {
                        tunnel_layer[idx] = layer as u8;
                        break;
                    }
                }

                for layer in 0..STRATA_LAYERS {
                    let rock = &geo.rocks[strata[idx][layer] as usize];
                    let effective_stability = rock.base_stability * rock_mass;
                    if rock.hardness >= 0.35
                        && effective_stability >= 0.64
                        && rock.permeability * wetness <= 0.72
                    {
                        foundation_layer[idx] = layer as u8;
                        break;
                    }
                }
            }
        }

        let mut world = Self {
            seed,
            map_key: map_key.to_owned(),
            width_m: preset.width_meters,
            grid_size: preset.grid_size,
            cell_m: preset.cell_meters,
            sea_level: geo.sea_level,
            lake_level: geo.lake_level,
            height,
            water,
            surface,
            strata,
            strata_stability,
            strata_water_risk,
            tunnel_layer,
            foundation_layer,
            surveyed: vec![0; len],
            candidates: Vec::new(),
            settled_site: None,
            surveyed_count: 0,
        };
        world.candidates = world.find_site_candidates(config);
        world
    }

    pub fn len(&self) -> usize {
        self.height.len()
    }

    pub fn is_empty(&self) -> bool {
        self.height.is_empty()
    }

    pub fn grid(&self) -> usize {
        self.grid_size as usize
    }

    pub fn index(&self, x: usize, y: usize) -> usize {
        y * self.grid() + x
    }

    pub fn world_to_cell(&self, x_m: f64, y_m: f64) -> Option<(usize, usize)> {
        if !(0.0..self.width_m).contains(&x_m) || !(0.0..self.width_m).contains(&y_m) {
            return None;
        }
        let gx = (x_m / self.cell_m).floor() as usize;
        let gy = (y_m / self.cell_m).floor() as usize;
        (gx < self.grid() && gy < self.grid()).then_some((gx, gy))
    }

    pub fn cell_center_m(&self, x: usize, y: usize) -> (f64, f64) {
        (
            (x as f64 + 0.5) * self.cell_m,
            (y as f64 + 0.5) * self.cell_m,
        )
    }

    pub fn height_at(&self, x: usize, y: usize) -> f32 {
        self.height[self.index(x, y)] as f32 / u16::MAX as f32
    }

    pub fn water_at(&self, x: usize, y: usize) -> WaterKind {
        WaterKind::from_u8(self.water[self.index(x, y)])
    }

    pub fn surface_at(&self, x: usize, y: usize) -> SurfaceKind {
        SurfaceKind::from_u8(self.surface[self.index(x, y)])
    }

    pub fn rock_mass(&self, idx: usize) -> f32 {
        self.strata_stability[idx] as f32 / 255.0
    }

    pub fn wetness(&self, idx: usize) -> f32 {
        self.strata_water_risk[idx] as f32 / 255.0
    }

    pub fn is_surveyed(&self, x: usize, y: usize) -> bool {
        self.surveyed[self.index(x, y)] != 0
    }

    pub fn tunnelable(&self, x: usize, y: usize) -> bool {
        self.tunnel_layer[self.index(x, y)] != NO_LAYER
    }

    pub fn settle(&mut self, site_id: u32) -> Result<&SiteCandidate, &'static str> {
        if !self
            .candidates
            .iter()
            .any(|candidate| candidate.id == site_id)
        {
            return Err("所选初始聚落不存在");
        }
        if let Some(previous) = self.settled_site {
            if previous != site_id {
                return Err("本地图已经建立初始聚落");
            }
        }
        self.settled_site = Some(site_id);
        self.candidates
            .iter()
            .find(|candidate| candidate.id == site_id)
            .ok_or("所选初始聚落不存在")
    }

    pub fn survey_quote(
        &self,
        x_m: f64,
        y_m: f64,
        radius_m: f64,
        config: &GameConfig,
    ) -> Result<(f64, u32), &'static str> {
        let cells = self.cells_in_circle(x_m, y_m, radius_m);
        let unrevealed = cells.iter().filter(|&&idx| self.surveyed[idx] == 0).count() as u32;
        if unrevealed == 0 {
            return Ok((0.0, 0));
        }
        let radius = radius_m.clamp(
            config.survey.min_radius_meters,
            config.survey.max_radius_meters,
        );
        let area_km2 = std::f64::consts::PI * radius * radius / 1_000_000.0;
        let full_cost =
            config.survey.base_cost + config.survey.cost_per_square_kilometre * area_km2;
        let total_cells = cells.len().max(1) as f64;
        let cost =
            full_cost * (unrevealed as f64 / total_cells) * config.economy.survey_cost_multiplier;
        Ok((cost.round(), unrevealed))
    }

    pub fn survey_circle(
        &mut self,
        x_m: f64,
        y_m: f64,
        radius_m: f64,
    ) -> Result<u32, &'static str> {
        if !(0.0..=self.width_m).contains(&x_m) || !(0.0..=self.width_m).contains(&y_m) {
            return Err("探测中心超出地图范围");
        }
        if radius_m <= 0.0 {
            return Err("探测半径必须大于 0");
        }
        let cells = self.cells_in_circle(x_m, y_m, radius_m);
        let mut revealed = 0_u32;
        for idx in cells {
            if self.surveyed[idx] == 0 {
                self.surveyed[idx] = 1;
                revealed += 1;
            }
        }
        self.surveyed_count += revealed as usize;
        Ok(revealed)
    }

    pub fn surveyed_cells(&self) -> usize {
        self.surveyed_count
    }

    pub fn refresh_surveyed_count(&mut self) {
        self.surveyed_count = self.surveyed.iter().filter(|&&value| value != 0).count();
    }

    fn cells_in_circle(&self, x_m: f64, y_m: f64, radius_m: f64) -> Vec<usize> {
        let n = self.grid();
        let c = radius_m.max(0.0) / self.cell_m;
        let cx = x_m / self.cell_m;
        let cy = y_m / self.cell_m;
        let min_x = (cx - c).floor().max(0.0) as usize;
        let max_x = (cx + c).ceil().min((n - 1) as f64) as usize;
        let min_y = (cy - c).floor().max(0.0) as usize;
        let max_y = (cy + c).ceil().min((n - 1) as f64) as usize;
        let r2 = radius_m * radius_m;
        let mut cells = Vec::new();
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let (cell_x, cell_y) = self.cell_center_m(x, y);
                let dx = cell_x - x_m;
                let dy = cell_y - y_m;
                if dx * dx + dy * dy <= r2 {
                    cells.push(y * n + x);
                }
            }
        }
        cells
    }

    fn find_site_candidates(&self, _config: &GameConfig) -> Vec<SiteCandidate> {
        let n = self.grid();
        if n < 16 {
            return Vec::new();
        }
        let fresh_distance = multi_source_distance(n, |idx| {
            matches!(
                self.water_at(idx % n, idx / n),
                WaterKind::Lake | WaterKind::River
            )
        });
        let sea_distance = multi_source_distance(n, |idx| self.water[idx] == WaterKind::Sea as u8);
        let step = (n / 56).max(1);
        let local_radius = if n >= 1024 { 5 } else { 3 };
        let mut raw = Vec::new();

        for gy in (step..n.saturating_sub(step)).step_by(step) {
            for gx in (step..n.saturating_sub(step)).step_by(step) {
                let idx = gy * n + gx;
                if self.water[idx] != WaterKind::None as u8 {
                    continue;
                }
                let mut min_h = f32::MAX;
                let mut max_h = f32::MIN;
                let mut water_count = 0_u32;
                let mut total = 0_u32;
                for y in gy.saturating_sub(local_radius)..=(gy + local_radius).min(n - 1) {
                    for x in gx.saturating_sub(local_radius)..=(gx + local_radius).min(n - 1) {
                        let h = self.height_at(x, y);
                        min_h = min_h.min(h);
                        max_h = max_h.max(h);
                        if self.water[y * n + x] != WaterKind::None as u8 {
                            water_count += 1;
                        }
                        total += 1;
                    }
                }
                let water_fraction = water_count as f32 / total.max(1) as f32;
                if water_fraction > 0.10 || max_h > 0.72 {
                    continue;
                }
                let flatness =
                    (1.0 - ((max_h - min_h) * 15.0 + water_fraction * 4.0)).clamp(0.0, 1.0);
                let fresh = fresh_distance[idx];
                let sea = sea_distance[idx];
                let fresh_access = distance_band_score(fresh, 8.0, 32.0, 70.0);
                let sea_access = distance_band_score(sea, 16.0, 55.0, 120.0) * 0.35;
                let height = self.height_at(gx, gy);
                let elevation_score = if (0.335..=0.59).contains(&height) {
                    1.0
                } else if height < 0.335 {
                    ((height - self.sea_level) / 0.035).clamp(0.0, 1.0)
                } else {
                    ((0.76 - height) / 0.17).clamp(0.0, 1.0)
                };
                let score =
                    flatness * 0.52 + fresh_access.max(sea_access) * 0.30 + elevation_score * 0.18;
                if score > 0.26 {
                    let (x_m, y_m) = self.cell_center_m(gx, gy);
                    raw.push(SiteCandidate {
                        id: 0,
                        x_m,
                        y_m,
                        score,
                        label: site_label(fresh, sea, flatness, height),
                    });
                }
            }
        }
        raw.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));

        let mut selected: Vec<SiteCandidate> = Vec::new();
        let min_distance = self.width_m * 0.22;
        for mut candidate in raw {
            if selected.iter().all(|existing| {
                let dx = existing.x_m - candidate.x_m;
                let dy = existing.y_m - candidate.y_m;
                dx * dx + dy * dy >= min_distance * min_distance
            }) {
                candidate.id = selected.len() as u32;
                selected.push(candidate);
                if selected.len() == 6 {
                    break;
                }
            }
        }
        if selected.is_empty() {
            selected.push(SiteCandidate {
                id: 0,
                x_m: self.width_m * 0.5,
                y_m: self.width_m * 0.5,
                score: 0.2,
                label: "中央平地".to_owned(),
            });
        }
        selected
    }

    pub fn surface_rgba(&self, config: &GameConfig) -> Vec<u8> {
        let n = self.grid();
        let mut pixels = vec![0_u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                let water_kind = self.water_at(x, y);
                let mut colour = if water_kind != WaterKind::None {
                    let base = match water_kind {
                        WaterKind::Sea => [99, 145, 179],
                        WaterKind::Lake => [111, 163, 187],
                        WaterKind::River => [83, 137, 174],
                        WaterKind::None => unreachable!(),
                    };
                    let depth = ((0.46 - self.height_at(x, y)) * 110.0).clamp(-18.0, 25.0);
                    [
                        (base[0] as f32 - depth).clamp(0.0, 255.0) as u8,
                        (base[1] as f32 - depth * 0.75).clamp(0.0, 255.0) as u8,
                        (base[2] as f32 - depth * 0.35).clamp(0.0, 255.0) as u8,
                    ]
                } else {
                    match self.surface_at(x, y) {
                        SurfaceKind::Sand => [216, 198, 150],
                        SurfaceKind::Soil => [194, 188, 157],
                        SurfaceKind::Mountain => {
                            let rock = &config.geology.rocks[self.strata[idx][0] as usize];
                            let c = parse_hex_color(&rock.color).unwrap_or([126, 126, 122]);
                            [
                                c[0].saturating_sub(20),
                                c[1].saturating_sub(18),
                                c[2].saturating_sub(14),
                            ]
                        }
                        SurfaceKind::ExposedRock => {
                            let rock = &config.geology.rocks[self.strata[idx][0] as usize];
                            parse_hex_color(&rock.color).unwrap_or([132, 132, 128])
                        }
                        SurfaceKind::Water => unreachable!(),
                    }
                };

                if water_kind == WaterKind::None {
                    let left = self.height_at(x.saturating_sub(1), y);
                    let right = self.height_at((x + 1).min(n - 1), y);
                    let up = self.height_at(x, y.saturating_sub(1));
                    let down = self.height_at(x, (y + 1).min(n - 1));
                    let dzdx = right - left;
                    let dzdy = down - up;
                    let light = (1.0 + dzdx * 4.2 - dzdy * 3.2).clamp(0.80, 1.18);
                    for channel in &mut colour {
                        *channel = (*channel as f32 * light).clamp(0.0, 255.0) as u8;
                    }
                    let contour = (self.height_at(x, y) * 42.0).floor();
                    let contour_right = (self.height_at((x + 1).min(n - 1), y) * 42.0).floor();
                    let contour_down = (self.height_at(x, (y + 1).min(n - 1)) * 42.0).floor();
                    if (contour != contour_right || contour != contour_down)
                        && (x + y) % 3 != 0
                        && self.surface_at(x, y) != SurfaceKind::Soil
                    {
                        for channel in &mut colour {
                            *channel = (*channel as f32 * 0.88) as u8;
                        }
                    }
                    let grain = hash_unit(x as i32, y as i32, self.seed ^ 0xCAFE_BABE);
                    let grain_factor = 0.97 + grain * 0.06;
                    for channel in &mut colour {
                        *channel = (*channel as f32 * grain_factor).clamp(0.0, 255.0) as u8;
                    }
                }

                let offset = idx * 4;
                pixels[offset] = colour[0];
                pixels[offset + 1] = colour[1];
                pixels[offset + 2] = colour[2];
                pixels[offset + 3] = 255;
            }
        }
        pixels
    }

    pub fn geology_rgba(&self, config: &GameConfig) -> Vec<u8> {
        let n = self.grid();
        let mut pixels = vec![0_u8; n * n * 4];
        let hidden = [29_u8, 40, 48];
        for y in 0..n {
            for x in 0..n {
                let idx = y * n + x;
                let water_kind = self.water_at(x, y);
                let colour = if self.surveyed[idx] == 0 {
                    if water_kind != WaterKind::None {
                        [53, 83, 104]
                    } else {
                        hidden
                    }
                } else {
                    let layer = if self.tunnel_layer[idx] != NO_LAYER {
                        self.tunnel_layer[idx] as usize
                    } else {
                        1
                    };
                    let rock = &config.geology.rocks[self.strata[idx][layer] as usize];
                    let mut c = parse_hex_color(&rock.color).unwrap_or([126, 126, 126]);
                    let shade = 0.72 + self.rock_mass(idx) * 0.34;
                    let blocked = self.tunnel_layer[idx] == NO_LAYER;
                    for channel in &mut c {
                        let mut value = (*channel as f32 * shade).clamp(0.0, 255.0);
                        if blocked {
                            value = value * 0.64 + 74.0 * 0.36;
                        }
                        *channel = value as u8;
                    }
                    c
                };
                let offset = idx * 4;
                pixels[offset] = colour[0];
                pixels[offset + 1] = colour[1];
                pixels[offset + 2] = colour[2];
                pixels[offset + 3] = 255;
            }
        }
        pixels
    }
}

fn layer_feasible(
    rock: &RockSpec,
    rock_mass: f32,
    wetness: f32,
    karst_field: f32,
    min_stability: f32,
    max_water: f32,
) -> bool {
    if !rock.tunnelable {
        return false;
    }
    let stability = rock.base_stability * rock_mass;
    let water = (rock.permeability * 0.58 + wetness * 0.42).clamp(0.0, 1.0);
    let karst_blocked = rock.cave_risk > 0.4 && karst_field > 0.24;
    stability >= min_stability && water <= max_water && !karst_blocked
}

fn coast_direction(seed: u64) -> (f32, f32) {
    match mix_u64(seed ^ 0xC0A5_7D1E) % 8 {
        0 => (1.0, 0.0),
        1 => (0.707, 0.707),
        2 => (0.0, 1.0),
        3 => (-0.707, 0.707),
        4 => (-1.0, 0.0),
        5 => (-0.707, -0.707),
        6 => (0.0, -1.0),
        _ => (0.707, -0.707),
    }
}

fn distance_band_score(distance_cells: u32, near: f32, ideal: f32, far: f32) -> f32 {
    if distance_cells == u32::MAX {
        return 0.0;
    }
    let d = distance_cells as f32;
    if d < near {
        (d / near.max(1.0)).clamp(0.0, 1.0)
    } else if d <= ideal {
        1.0
    } else if d < far {
        1.0 - (d - ideal) / (far - ideal)
    } else {
        0.0
    }
}

pub fn estimate_settlement_population(score: f32) -> u32 {
    (720.0 + score.clamp(0.0, 1.0) * 1_760.0).round() as u32
}

fn site_label(fresh_distance: u32, sea_distance: u32, flatness: f32, height: f32) -> String {
    if fresh_distance <= 28 {
        "滨水台地".to_owned()
    } else if sea_distance <= 48 {
        "近海平原".to_owned()
    } else if height > 0.49 {
        "高台平地".to_owned()
    } else if flatness > 0.82 {
        "开阔平原".to_owned()
    } else {
        "河谷盆地".to_owned()
    }
}

fn neighbors4(x: usize, y: usize, n: usize) -> impl Iterator<Item = (usize, usize)> {
    let mut items = [(0_usize, 0_usize); 4];
    let mut count = 0;
    if x > 0 {
        items[count] = (x - 1, y);
        count += 1;
    }
    if y > 0 {
        items[count] = (x, y - 1);
        count += 1;
    }
    if x + 1 < n {
        items[count] = (x + 1, y);
        count += 1;
    }
    if y + 1 < n {
        items[count] = (x, y + 1);
        count += 1;
    }
    items.into_iter().take(count)
}

fn neighbors8(x: usize, y: usize, n: usize) -> impl Iterator<Item = (usize, usize)> {
    let mut items = [(0_usize, 0_usize); 8];
    let mut count = 0;
    for dy in -1_i32..=1 {
        for dx in -1_i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx >= 0 && ny >= 0 && (nx as usize) < n && (ny as usize) < n {
                items[count] = (nx as usize, ny as usize);
                count += 1;
            }
        }
    }
    items.into_iter().take(count)
}

fn multi_source_distance(n: usize, is_source: impl Fn(usize) -> bool) -> Vec<u32> {
    let len = n * n;
    let mut distance = vec![u32::MAX; len];
    let mut queue = VecDeque::new();
    for (idx, value) in distance.iter_mut().enumerate() {
        if is_source(idx) {
            *value = 0;
            queue.push_back(idx);
        }
    }
    while let Some(idx) = queue.pop_front() {
        let next_distance = distance[idx].saturating_add(1);
        let x = idx % n;
        let y = idx / n;
        for (nx, ny) in neighbors4(x, y, n) {
            let next = ny * n + nx;
            if distance[next] > next_distance {
                distance[next] = next_distance;
                queue.push_back(next);
            }
        }
    }
    distance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_world_is_deterministic() {
        let config = GameConfig::load_embedded().unwrap();
        let preset = config.map_presets.get("local").unwrap();
        let a = World::generate(12345, "local", preset, &config);
        let b = World::generate(12345, "local", preset, &config);
        assert_eq!(a.height, b.height);
        assert_eq!(a.water, b.water);
        assert_eq!(a.strata, b.strata);
        assert_eq!(a.candidates.len(), b.candidates.len());
        assert_eq!(a.tunnel_layer, b.tunnel_layer);
    }

    #[test]
    fn world_contains_water_land_and_tunnel_classes() {
        let config = GameConfig::load_embedded().unwrap();
        let preset = config.map_presets.get("local").unwrap();
        let world = World::generate(20261231, "local", preset, &config);
        let sea = world
            .water
            .iter()
            .filter(|&&w| w == WaterKind::Sea as u8)
            .count();
        let fresh = world.water.iter().filter(|&&w| matches!(w, 2 | 3)).count();
        let tunnelable = world
            .tunnel_layer
            .iter()
            .filter(|&&l| l != NO_LAYER)
            .count();
        let blocked = world.tunnel_layer.len() - tunnelable;
        assert!(sea > 1000, "地图应生成可见海域，实际 {sea}");
        assert!(fresh > 100, "地图应生成河流或湖泊，实际 {fresh}");
        assert!(tunnelable > 5000, "应存在可挖隧道区域，实际 {tunnelable}");
        assert!(blocked > 5000, "应存在禁止隧道区域，实际 {blocked}");
        assert!(!world.candidates.is_empty());
        let populations: std::collections::BTreeSet<u32> = world
            .candidates
            .iter()
            .map(|candidate| estimate_settlement_population(candidate.score))
            .collect();
        assert!(populations.len() >= 2, "不同选址应具有不同的人口发展潜力");
    }

    #[test]
    fn surveying_is_permanent_and_priced_by_new_cells() {
        let config = GameConfig::load_embedded().unwrap();
        let preset = config.map_presets.get("local").unwrap();
        let mut world = World::generate(7, "local", preset, &config);
        assert_eq!(world.surveyed_cells(), 0);
        let (first_cost, first_cells) = world.survey_quote(6400.0, 6400.0, 800.0, &config).unwrap();
        assert!(first_cost > 0.0);
        assert!(first_cells > 0);
        let revealed = world.survey_circle(6400.0, 6400.0, 800.0).unwrap();
        assert_eq!(revealed, first_cells);
        assert_eq!(world.surveyed_cells(), revealed as usize);
        let (second_cost, second_cells) =
            world.survey_quote(6400.0, 6400.0, 800.0, &config).unwrap();
        assert_eq!(second_cost, 0.0);
        assert_eq!(second_cells, 0);
    }
}

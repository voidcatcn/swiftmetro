use serde::{Deserialize, Serialize};

use crate::rng::Rng;
use crate::world::{SurfaceKind, WaterKind, World};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildingKind {
    Residential,
    Workplace,
    Mall,
    Hospital,
}

impl BuildingKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Residential => "住宅",
            Self::Workplace => "工作场所",
            Self::Mall => "商场",
            Self::Hospital => "医院",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Building {
    pub id: u32,
    pub cell_x: u32,
    pub cell_y: u32,
    pub x_m: f64,
    pub y_m: f64,
    pub kind: BuildingKind,
    pub level: u8,
    pub residents: u32,
    pub jobs: u32,
    pub value: f64,
    pub established_day: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityState {
    pub buildings: Vec<Building>,
    next_id: u32,
    pub last_growth_day: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct GrowthAnchor {
    pub x_m: f64,
    pub y_m: f64,
    pub service_weight: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlockedArea {
    pub x_m: f64,
    pub y_m: f64,
    pub radius_m: f64,
}

struct SpawnRequest<'a> {
    center_x: usize,
    center_y: usize,
    radius_cells: i32,
    kind: BuildingKind,
    level: u8,
    blocked: &'a [BlockedArea],
    day: u64,
}

#[derive(Debug, Clone, Default)]
pub struct DemolitionQuote {
    pub building_ids: Vec<u32>,
    pub cost: f64,
    pub residents: u32,
    pub jobs: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CityGrowthReport {
    pub game_day: u64,
    pub spawned: u32,
    pub upgraded: u32,
    pub population: u32,
    pub jobs: u32,
    pub buildings: u32,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CitySummary {
    pub population: u32,
    pub jobs: u32,
    pub buildings: u32,
    pub hospital_coverage: f64,
}

impl CityState {
    pub fn empty() -> Self {
        Self {
            buildings: Vec::new(),
            next_id: 1,
            last_growth_day: 0,
        }
    }

    pub fn initialize(
        world: &World,
        site_x_m: f64,
        site_y_m: f64,
        target_population: u32,
        seed: u64,
        day: u64,
    ) -> Self {
        let mut city = Self {
            buildings: Vec::new(),
            next_id: 1,
            last_growth_day: day,
        };
        let Some((site_x, site_y)) = world.world_to_cell(site_x_m, site_y_m) else {
            return city;
        };
        let target_population = target_population.max(450);
        let mut rng = Rng::new(
            seed ^ 0x4349_5459_0000_0001
                ^ (target_population as u64).wrapping_mul(0x9E37_79B9)
                ^ (site_x as u64).rotate_left(17)
                ^ site_y as u64,
        );
        let radius_cells = ((760.0 + target_population as f64 * 0.16).clamp(760.0, 1_120.0)
            / world.cell_m)
            .round() as i32;

        let home_count = (target_population / 120).clamp(8, 18) as usize;
        let mut home_levels = vec![1_u8; home_count];
        let mut extra = target_population.saturating_sub(home_count as u32 * 90);
        for level in &mut home_levels {
            if extra < 90 {
                break;
            }
            *level = 2;
            extra -= 90;
        }
        for level in &mut home_levels {
            if *level != 2 || extra < 140 {
                continue;
            }
            *level = 3;
            extra -= 140;
        }
        for level in home_levels {
            let _ = city.spawn_near_cell(
                world,
                SpawnRequest {
                    center_x: site_x,
                    center_y: site_y,
                    radius_cells,
                    kind: BuildingKind::Residential,
                    level,
                    blocked: &[],
                    day,
                },
                &mut rng,
            );
        }

        let workplace_count = (target_population / 340).clamp(3, 8) as usize;
        for index in 0..workplace_count {
            let level = if target_population >= 1_800 && index % 3 == 2 {
                2
            } else {
                1
            };
            let _ = city.spawn_near_cell(
                world,
                SpawnRequest {
                    center_x: site_x,
                    center_y: site_y,
                    radius_cells,
                    kind: BuildingKind::Workplace,
                    level,
                    blocked: &[],
                    day,
                },
                &mut rng,
            );
        }

        let mall_count = (target_population / 620).clamp(2, 5) as usize;
        for _ in 0..mall_count {
            let _ = city.spawn_near_cell(
                world,
                SpawnRequest {
                    center_x: site_x,
                    center_y: site_y,
                    radius_cells,
                    kind: BuildingKind::Mall,
                    level: 1,
                    blocked: &[],
                    day,
                },
                &mut rng,
            );
        }
        city
    }

    pub fn summary(&self) -> CitySummary {
        let population = self
            .buildings
            .iter()
            .map(|building| building.residents)
            .sum();
        let jobs = self.buildings.iter().map(|building| building.jobs).sum();
        CitySummary {
            population,
            jobs,
            buildings: self.buildings.len() as u32,
            hospital_coverage: self.hospital_coverage(),
        }
    }

    pub fn hospital_coverage(&self) -> f64 {
        let hospitals: Vec<(f64, f64)> = self
            .buildings
            .iter()
            .filter(|building| building.kind == BuildingKind::Hospital)
            .map(|building| (building.x_m, building.y_m))
            .collect();
        if hospitals.is_empty() {
            return 0.0;
        }
        let mut covered = 0.0;
        let mut total = 0.0;
        for building in &self.buildings {
            let weight = building.residents.max(1) as f64;
            total += weight;
            let nearest = hospitals
                .iter()
                .map(|(x, y)| (building.x_m - x).powi(2) + (building.y_m - y).powi(2))
                .fold(f64::INFINITY, f64::min);
            if nearest <= 2_200.0_f64.powi(2) {
                covered += weight;
            }
        }
        if total > 0.0 {
            covered / total
        } else {
            0.0
        }
    }

    pub fn growth_tick(
        &mut self,
        world: &World,
        anchors: &[GrowthAnchor],
        blocked: &[BlockedArea],
        game_day: u64,
        seed: u64,
    ) -> CityGrowthReport {
        if game_day <= self.last_growth_day {
            return self.empty_report(game_day);
        }
        self.last_growth_day = game_day;
        let mut rng = Rng::new(
            seed ^ 0x4752_4F57_5448
                ^ game_day.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ self.buildings.len() as u64,
        );
        let mut spawned = 0_u32;
        let mut upgraded = 0_u32;
        let summary = self.summary();

        let need_hospital = !self
            .buildings
            .iter()
            .any(|building| building.kind == BuildingKind::Hospital)
            && summary.population >= 900;

        if need_hospital {
            let center = anchors
                .iter()
                .max_by(|a, b| {
                    a.service_weight
                        .partial_cmp(&b.service_weight)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|anchor| (anchor.x_m, anchor.y_m))
                .or_else(|| {
                    self.buildings
                        .first()
                        .map(|building| (building.x_m, building.y_m))
                });
            if let Some((x_m, y_m)) = center {
                if let Some((cx, cy)) = world.world_to_cell(x_m, y_m) {
                    let radius = (1_250.0 / world.cell_m).round() as i32;
                    if self
                        .spawn_near_cell(
                            world,
                            SpawnRequest {
                                center_x: cx,
                                center_y: cy,
                                radius_cells: radius,
                                kind: BuildingKind::Hospital,
                                level: 1,
                                blocked,
                                day: game_day,
                            },
                            &mut rng,
                        )
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
        }

        if anchors.is_empty() {
            // A settlement can grow slowly by itself, but metro accessibility drives real growth.
            if game_day.is_multiple_of(4) && summary.buildings < 180 {
                if let Some((cx, cy)) = self
                    .buildings
                    .first()
                    .and_then(|building| world.world_to_cell(building.x_m, building.y_m))
                {
                    let radius = (1_100.0 / world.cell_m).round() as i32;
                    let kind = self.next_growth_kind(&mut rng);
                    if self
                        .spawn_near_cell(
                            world,
                            SpawnRequest {
                                center_x: cx,
                                center_y: cy,
                                radius_cells: radius,
                                kind,
                                level: 1,
                                blocked,
                                day: game_day,
                            },
                            &mut rng,
                        )
                        .is_some()
                    {
                        spawned += 1;
                    }
                }
            }
        } else if summary.buildings < 420 {
            for anchor in anchors {
                let weight = anchor.service_weight.clamp(0.5, 2.5);
                if !rng.chance((0.30 + weight * 0.18).min(0.78) as f32) {
                    continue;
                }
                let Some((cx, cy)) = world.world_to_cell(anchor.x_m, anchor.y_m) else {
                    continue;
                };
                let radius_cells = ((650.0 + weight * 420.0) / world.cell_m).round() as i32;
                let kind = self.next_growth_kind(&mut rng);
                if self
                    .spawn_near_cell(
                        world,
                        SpawnRequest {
                            center_x: cx,
                            center_y: cy,
                            radius_cells,
                            kind,
                            level: 1,
                            blocked,
                            day: game_day,
                        },
                        &mut rng,
                    )
                    .is_some()
                {
                    spawned += 1;
                }
            }
            if game_day.is_multiple_of(2) {
                upgraded = self.upgrade_near_anchor(anchors, &mut rng, game_day);
            }
        }

        let result = CityGrowthReport {
            game_day,
            spawned,
            upgraded,
            population: self
                .buildings
                .iter()
                .map(|building| building.residents)
                .sum(),
            jobs: self.buildings.iter().map(|building| building.jobs).sum(),
            buildings: self.buildings.len() as u32,
        };
        let _ = seed;
        result
    }

    pub fn demolition_quote(
        &self,
        world: &World,
        areas: &[BlockedArea],
        compensation_multiplier: f64,
    ) -> DemolitionQuote {
        let mut quote = DemolitionQuote::default();
        for building in &self.buildings {
            let radius_m = building_radius_m(building.level);
            let affected = areas.iter().any(|area| {
                let distance = (building.x_m - area.x_m).hypot(building.y_m - area.y_m);
                distance <= radius_m + area.radius_m
                    && world
                        .world_to_cell(area.x_m, area.y_m)
                        .is_some_and(|(x, y)| world.water_at(x, y) == WaterKind::None)
            });
            if affected {
                quote.building_ids.push(building.id);
                quote.cost += building.value * compensation_multiplier;
                quote.residents = quote.residents.saturating_add(building.residents);
                quote.jobs = quote.jobs.saturating_add(building.jobs);
            }
        }
        quote.cost = quote.cost.round();
        quote
    }

    pub fn apply_demolition(&mut self, quote: &DemolitionQuote) -> (u32, u32) {
        let mut removed_residents = 0_u32;
        let mut removed_jobs = 0_u32;
        self.buildings.retain(|building| {
            if quote.building_ids.contains(&building.id) {
                removed_residents = removed_residents.saturating_add(building.residents);
                removed_jobs = removed_jobs.saturating_add(building.jobs);
                false
            } else {
                true
            }
        });
        (removed_residents, removed_jobs)
    }

    pub fn building_by_id(&self, id: u32) -> Option<&Building> {
        self.buildings.iter().find(|building| building.id == id)
    }

    fn empty_report(&self, game_day: u64) -> CityGrowthReport {
        CityGrowthReport {
            game_day,
            spawned: 0,
            upgraded: 0,
            population: self
                .buildings
                .iter()
                .map(|building| building.residents)
                .sum(),
            jobs: self.buildings.iter().map(|building| building.jobs).sum(),
            buildings: self.buildings.len() as u32,
        }
    }

    fn next_growth_kind(&self, rng: &mut Rng) -> BuildingKind {
        let has_hospital = self
            .buildings
            .iter()
            .any(|building| building.kind == BuildingKind::Hospital);
        let hospital_target = self.buildings.len() / 18;
        let hospital_count = self
            .buildings
            .iter()
            .filter(|building| building.kind == BuildingKind::Hospital)
            .count();
        if has_hospital && hospital_count <= hospital_target && rng.chance(0.12) {
            return BuildingKind::Hospital;
        }
        let roll = rng.next_f32();
        if roll < 0.52 {
            BuildingKind::Residential
        } else if roll < 0.78 {
            BuildingKind::Workplace
        } else {
            BuildingKind::Mall
        }
    }

    fn spawn_near_cell(
        &mut self,
        world: &World,
        request: SpawnRequest<'_>,
        rng: &mut Rng,
    ) -> Option<u32> {
        let SpawnRequest {
            center_x,
            center_y,
            radius_cells,
            kind,
            level,
            blocked,
            day,
        } = request;
        let n = world.grid() as i32;
        let min_spacing = if world.grid() >= 1024 { 5 } else { 4 };
        for _ in 0..600 {
            let dx = rng.range_u32(0, (radius_cells * 2 + 1) as u32) as i32 - radius_cells;
            let dy = rng.range_u32(0, (radius_cells * 2 + 1) as u32) as i32 - radius_cells;
            if dx * dx + dy * dy > radius_cells * radius_cells || dx * dx + dy * dy < 9 {
                continue;
            }
            let x = center_x as i32 + dx;
            let y = center_y as i32 + dy;
            if x < 1 || y < 1 || x >= n - 1 || y >= n - 1 {
                continue;
            }
            let x = x as usize;
            let y = y as usize;
            if !cell_is_buildable(world, x, y) || !self.is_space_free(world, x, y, min_spacing) {
                continue;
            }
            let (candidate_x_m, candidate_y_m) = world.cell_center_m(x, y);
            if blocked.iter().any(|area| {
                (candidate_x_m - area.x_m).hypot(candidate_y_m - area.y_m) <= area.radius_m + 65.0
            }) {
                continue;
            }
            return Some(self.push_building(world, x, y, kind, level, day));
        }
        None
    }

    fn push_building(
        &mut self,
        world: &World,
        x: usize,
        y: usize,
        kind: BuildingKind,
        level: u8,
        day: u64,
    ) -> u32 {
        let (x_m, y_m) = world.cell_center_m(x, y);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let (residents, jobs, value) = building_metrics(kind, level);
        self.buildings.push(Building {
            id,
            cell_x: x as u32,
            cell_y: y as u32,
            x_m,
            y_m,
            kind,
            level,
            residents,
            jobs,
            value,
            established_day: day,
        });
        id
    }

    fn is_space_free(&self, _world: &World, x: usize, y: usize, min_spacing: i32) -> bool {
        let min_distance_sq = min_spacing * min_spacing;
        self.buildings.iter().all(|building| {
            let dx = building.cell_x as i32 - x as i32;
            let dy = building.cell_y as i32 - y as i32;
            dx * dx + dy * dy >= min_distance_sq
        })
    }

    fn upgrade_near_anchor(&mut self, anchors: &[GrowthAnchor], rng: &mut Rng, day: u64) -> u32 {
        let candidates: Vec<usize> = self
            .buildings
            .iter()
            .enumerate()
            .filter_map(|(index, building)| {
                let near_anchor = anchors.iter().any(|anchor| {
                    (building.x_m - anchor.x_m).hypot(building.y_m - anchor.y_m) <= 1_000.0
                });
                (near_anchor && building.kind != BuildingKind::Hospital && building.level < 3)
                    .then_some(index)
            })
            .collect();
        if candidates.is_empty() {
            return 0;
        }
        let mut upgraded = 0_u32;
        let mut used_indices = Vec::new();
        for _ in 0..anchors.len().min(3) {
            if !rng.chance(0.55) {
                continue;
            }
            let index = candidates[rng.range_u32(0, candidates.len() as u32) as usize];
            if used_indices.contains(&index) || self.buildings[index].level >= 3 {
                continue;
            }
            used_indices.push(index);
            let building = &mut self.buildings[index];
            building.level = building.level.saturating_add(1);
            let (residents, jobs, value) = building_metrics(building.kind, building.level);
            building.residents = residents;
            building.jobs = jobs;
            building.value = value;
            building.established_day = day.min(building.established_day);
            upgraded += 1;
        }
        upgraded
    }
}

pub fn building_radius_m(level: u8) -> f64 {
    52.0 + (level.saturating_sub(1) as f64) * 16.0
}

fn building_metrics(kind: BuildingKind, level: u8) -> (u32, u32, f64) {
    let level = level.max(1) as f64;
    match kind {
        BuildingKind::Residential => (
            (90.0 * level) as u32,
            0,
            1_200_000.0 * (1.0 + (level - 1.0) * 0.8),
        ),
        BuildingKind::Workplace => (
            0,
            (80.0 * level) as u32,
            1_800_000.0 * (1.0 + (level - 1.0) * 0.8),
        ),
        BuildingKind::Mall => (
            0,
            (50.0 * level) as u32,
            2_400_000.0 * (1.0 + (level - 1.0) * 0.9),
        ),
        BuildingKind::Hospital => (0, (70.0 * level) as u32, 6_000_000.0 * level),
    }
}

fn cell_is_buildable(world: &World, x: usize, y: usize) -> bool {
    world.water_at(x, y) == WaterKind::None
        && world.surface_at(x, y) != SurfaceKind::Mountain
        && world.height_at(x, y) <= 0.70
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GameConfig;
    use crate::world::estimate_settlement_population;

    fn world(seed: u64) -> World {
        let config = GameConfig::load_embedded().unwrap();
        let preset = config.map_presets.get("local").unwrap();
        World::generate(seed, "local", preset, &config)
    }

    #[test]
    fn initial_town_has_homes_jobs_and_shops() {
        let world = world(20261231);
        let site = &world.candidates[0];
        let city = CityState::initialize(
            &world,
            site.x_m,
            site.y_m,
            estimate_settlement_population(site.score),
            20261231,
            0,
        );
        assert!(city
            .buildings
            .iter()
            .any(|b| b.kind == BuildingKind::Residential));
        assert!(city
            .buildings
            .iter()
            .any(|b| b.kind == BuildingKind::Workplace));
        assert!(city.buildings.iter().any(|b| b.kind == BuildingKind::Mall));
        assert!(city.summary().population > 500);
    }

    #[test]
    fn metro_anchors_drive_daily_growth_and_hospital() {
        let world = world(9);
        let site = &world.candidates[0];
        let mut city = CityState::initialize(
            &world,
            site.x_m,
            site.y_m,
            estimate_settlement_population(site.score),
            9,
            0,
        );
        let before = city.buildings.len();
        let anchors = vec![GrowthAnchor {
            x_m: site.x_m,
            y_m: site.y_m,
            service_weight: 1.6,
        }];
        let report = city.growth_tick(&world, &anchors, &[], 1, 9);
        assert!(report.spawned >= 1);
        assert!(city.buildings.len() > before);
        assert!(city
            .buildings
            .iter()
            .any(|b| b.kind == BuildingKind::Hospital));
    }

    #[test]
    fn demolition_quote_removes_affected_buildings_only_on_apply() {
        let world = world(12);
        let site = &world.candidates[0];
        let mut city = CityState::initialize(
            &world,
            site.x_m,
            site.y_m,
            estimate_settlement_population(site.score),
            12,
            0,
        );
        let target = city.buildings[0].clone();
        let quote = city.demolition_quote(
            &world,
            &[BlockedArea {
                x_m: target.x_m,
                y_m: target.y_m,
                radius_m: 25.0,
            }],
            1.0,
        );
        assert!(quote.building_ids.contains(&target.id));
        assert!(quote.cost > 0.0);
        let before = city.buildings.len();
        city.apply_demolition(&quote);
        assert!(city.buildings.len() < before);
        assert!(!city.buildings.iter().any(|b| b.id == target.id));
    }
}

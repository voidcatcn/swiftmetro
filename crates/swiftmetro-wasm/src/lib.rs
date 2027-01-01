use std::fmt::Display;

use serde::Deserialize;
use serde_json::json;
use swiftmetro_core::decode_game;
use swiftmetro_core::{
    GameConfig, GameState, StationForm, StationPlanRequest, StructureMode, SurfaceKind,
    TrackPlanRequest, WaterKind,
};
use wasm_bindgen::prelude::*;

fn js_error(error: impl Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

#[wasm_bindgen]
pub fn game_rules_json() -> Result<String, JsValue> {
    let config = GameConfig::load_embedded().map_err(js_error)?;
    serde_json::to_string_pretty(&config).map_err(js_error)
}

#[wasm_bindgen]
pub fn swiftmetro_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StationInput {
    #[serde(default)]
    name: String,
    form: String,
    template_id: String,
    platform_length_cars: u8,
    line_capacity: u8,
}

#[wasm_bindgen]
pub struct SwiftMetroGame {
    inner: GameState,
}

#[wasm_bindgen]
impl SwiftMetroGame {
    #[wasm_bindgen(constructor)]
    pub fn new(
        seed: u32,
        map_key: &str,
        budget_mode: &str,
        goal_key: &str,
    ) -> Result<SwiftMetroGame, JsValue> {
        let inner =
            GameState::new(seed as u64, map_key, budget_mode, goal_key).map_err(js_error)?;
        Ok(Self { inner })
    }

    pub fn snapshot_json(&self) -> String {
        self.inner.snapshot_json()
    }

    pub fn dynamic_snapshot_json(&self) -> String {
        self.inner.dynamic_snapshot_json()
    }

    pub fn save_bytes(&self) -> Result<Vec<u8>, JsValue> {
        swiftmetro_core::encode_game(&self.inner).map_err(js_error)
    }

    pub fn load(bytes: &[u8]) -> Result<SwiftMetroGame, JsValue> {
        let inner = decode_game(bytes).map_err(js_error)?;
        Ok(Self { inner })
    }

    pub fn surface_rgba(&self) -> Vec<u8> {
        self.inner.surface_rgba()
    }

    pub fn geology_rgba(&self) -> Vec<u8> {
        self.inner.geology_rgba()
    }

    pub fn settle(&mut self, site_id: u32) -> Result<String, JsValue> {
        self.inner.settle(site_id).map_err(js_error)?;
        Ok(self.inner.snapshot_json())
    }

    pub fn survey_quote_json(&self, x_m: f64, y_m: f64, radius_m: f64) -> Result<String, JsValue> {
        let quote = self
            .inner
            .survey_quote(x_m, y_m, radius_m)
            .map_err(js_error)?;
        serde_json::to_string(&quote).map_err(js_error)
    }

    pub fn survey_circle_json(
        &mut self,
        x_m: f64,
        y_m: f64,
        radius_m: f64,
    ) -> Result<String, JsValue> {
        let outcome = self
            .inner
            .survey_circle(x_m, y_m, radius_m)
            .map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn advance_ms(&mut self, delta_ms: u32) -> Result<bool, JsValue> {
        Ok(self.inner.advance_ms(delta_ms as u64))
    }

    pub fn add_track_node(&mut self, x_m: f64, y_m: f64) -> Result<u32, JsValue> {
        self.inner.add_track_node(x_m, y_m).map_err(js_error)
    }

    pub fn station_quote_json(
        &self,
        x_m: f64,
        y_m: f64,
        input_json: &str,
    ) -> Result<String, JsValue> {
        let request = station_request(x_m, y_m, input_json)?;
        let quote = self.inner.preview_station(&request).map_err(js_error)?;
        serde_json::to_string(&quote).map_err(js_error)
    }

    pub fn build_station_json(
        &mut self,
        x_m: f64,
        y_m: f64,
        input_json: &str,
    ) -> Result<String, JsValue> {
        let request = station_request(x_m, y_m, input_json)?;
        let outcome = self.inner.build_station(&request).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn station_upgrade_quote_json(
        &self,
        station_id: u32,
        input_json: &str,
    ) -> Result<String, JsValue> {
        let request = station_request(0.0, 0.0, input_json)?;
        let quote = self
            .inner
            .preview_station_upgrade(station_id, &request)
            .map_err(js_error)?;
        serde_json::to_string(&quote).map_err(js_error)
    }

    pub fn upgrade_station_json(
        &mut self,
        station_id: u32,
        input_json: &str,
    ) -> Result<String, JsValue> {
        let request = station_request(0.0, 0.0, input_json)?;
        let outcome = self
            .inner
            .upgrade_station(station_id, &request)
            .map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn track_quote_json(
        &self,
        from_node_id: u32,
        target_x_m: f64,
        target_y_m: f64,
        target_node_id: u32,
        mode: &str,
        start_heading_degrees: f64,
        end_heading_degrees: f64,
    ) -> Result<String, JsValue> {
        let mode = StructureMode::parse(mode).ok_or_else(|| js_error("未知轨道结构形式"))?;
        let request = TrackPlanRequest {
            from_node_id,
            target_x_m,
            target_y_m,
            target_node_id: (target_node_id != 0).then_some(target_node_id),
            requested_mode: mode,
            start_heading_override_rad: start_heading_degrees
                .is_finite()
                .then(|| start_heading_degrees.to_radians()),
            end_heading_override_rad: end_heading_degrees
                .is_finite()
                .then(|| end_heading_degrees.to_radians()),
        };
        let quote = self.inner.preview_track(&request).map_err(js_error)?;
        serde_json::to_string(&quote).map_err(js_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_track_json(
        &mut self,
        from_node_id: u32,
        target_x_m: f64,
        target_y_m: f64,
        target_node_id: u32,
        mode: &str,
        start_heading_degrees: f64,
        end_heading_degrees: f64,
    ) -> Result<String, JsValue> {
        let mode = StructureMode::parse(mode).ok_or_else(|| js_error("未知轨道结构形式"))?;
        let request = TrackPlanRequest {
            from_node_id,
            target_x_m,
            target_y_m,
            target_node_id: (target_node_id != 0).then_some(target_node_id),
            requested_mode: mode,
            start_heading_override_rad: start_heading_degrees
                .is_finite()
                .then(|| start_heading_degrees.to_radians()),
            end_heading_override_rad: end_heading_degrees
                .is_finite()
                .then(|| end_heading_degrees.to_radians()),
        };
        let outcome = self.inner.build_track(&request).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn set_node_heading(&mut self, node_id: u32, heading_degrees: f64) -> Result<(), JsValue> {
        self.inner
            .set_node_heading(node_id, heading_degrees)
            .map_err(js_error)
    }

    pub fn create_line(&mut self, name: &str, color: &str) -> u32 {
        self.inner.create_line(name, color)
    }

    pub fn add_line_waypoint_json(
        &mut self,
        line_id: u32,
        node_id: u32,
    ) -> Result<String, JsValue> {
        let outcome = self
            .inner
            .add_line_waypoint(line_id, node_id)
            .map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn remove_last_line_waypoint_json(&mut self, line_id: u32) -> Result<String, JsValue> {
        let outcome = self
            .inner
            .remove_last_line_waypoint(line_id)
            .map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn clear_line_json(&mut self, line_id: u32) -> Result<String, JsValue> {
        let outcome = self.inner.clear_line(line_id).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn set_line_loop_json(
        &mut self,
        line_id: u32,
        closed_loop: bool,
    ) -> Result<String, JsValue> {
        let outcome = self
            .inner
            .set_line_loop(line_id, closed_loop)
            .map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn set_line_service_json(
        &mut self,
        line_id: u32,
        composition: &str,
        train_count: u32,
    ) -> Result<String, JsValue> {
        let plan = self
            .inner
            .set_line_service(line_id, composition, train_count)
            .map_err(js_error)?;
        serde_json::to_string(&plan).map_err(js_error)
    }

    pub fn set_line_platform(
        &mut self,
        line_id: u32,
        station_id: u32,
        track: u8,
    ) -> Result<(), JsValue> {
        self.inner
            .set_line_platform(line_id, station_id, track)
            .map_err(js_error)
    }

    pub fn set_edge_direction(&mut self, edge_id: u32, direction: &str) -> Result<(), JsValue> {
        self.inner
            .set_edge_direction(edge_id, direction)
            .map_err(js_error)
    }

    pub fn set_edge_priority(&mut self, edge_id: u32, priority: u8) -> Result<(), JsValue> {
        self.inner
            .set_edge_priority(edge_id, priority)
            .map_err(js_error)
    }

    pub fn remove_station_json(&mut self, station_id: u32) -> Result<String, JsValue> {
        let outcome = self.inner.remove_station(station_id).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn remove_track_edge_json(&mut self, edge_id: u32) -> Result<String, JsValue> {
        let outcome = self.inner.remove_track_edge(edge_id).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn remove_track_node_json(&mut self, node_id: u32) -> Result<String, JsValue> {
        let outcome = self.inner.remove_track_node(node_id).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn delete_line_json(&mut self, line_id: u32) -> Result<String, JsValue> {
        let outcome = self.inner.delete_line(line_id).map_err(js_error)?;
        serde_json::to_string(&outcome).map_err(js_error)
    }

    pub fn probe_cell_json(
        &self,
        x_m: f64,
        y_m: f64,
        geology_view: bool,
    ) -> Result<String, JsValue> {
        let world = &self.inner.world;
        let (gx, gy) = world
            .world_to_cell(x_m, y_m)
            .ok_or_else(|| js_error("坐标超出地图范围"))?;
        let idx = world.index(gx, gy);
        let water = match world.water_at(gx, gy) {
            WaterKind::None => "none",
            WaterKind::Sea => "sea",
            WaterKind::Lake => "lake",
            WaterKind::River => "river",
        };
        let surface = match world.surface_at(gx, gy) {
            SurfaceKind::Soil => "soil",
            SurfaceKind::Sand => "sand",
            SurfaceKind::ExposedRock => "exposedRock",
            SurfaceKind::Mountain => "mountain",
            SurfaceKind::Water => "water",
        };
        let surveyed = world.surveyed[idx] != 0;
        let mut response = json!({
            "cellX": gx,
            "cellY": gy,
            "xMeters": x_m,
            "yMeters": y_m,
            "elevationMeters": (world.height_at(gx, gy) * 1800.0).round(),
            "water": water,
            "surface": surface,
            "surveyed": surveyed,
            "geologyView": geology_view
        });
        if geology_view && surveyed {
            let rocks = &self.inner.config.geology.rocks;
            let layers: Vec<_> = (0..4)
                .map(|layer| {
                    let rock = &rocks[world.strata[idx][layer] as usize];
                    json!({
                        "layer": layer,
                        "rockId": rock.id,
                        "rockName": rock.name,
                        "hardness": rock.hardness,
                        "stability": rock.base_stability * world.rock_mass(idx),
                        "waterRisk": (rock.permeability * 0.58 + world.wetness(idx) * 0.42).clamp(0.0, 1.0)
                    })
                })
                .collect();
            let tunnel_layer = world.tunnel_layer[idx];
            let tunnel_rock = if tunnel_layer == u8::MAX {
                None
            } else {
                Some(
                    rocks[world.strata[idx][tunnel_layer as usize] as usize]
                        .name
                        .clone(),
                )
            };
            response["strata"] = json!(layers);
            response["tunnelable"] = json!(tunnel_layer != u8::MAX);
            response["tunnelRock"] = json!(tunnel_rock);
        }
        Ok(response.to_string())
    }
}

fn station_request(x_m: f64, y_m: f64, input_json: &str) -> Result<StationPlanRequest, JsValue> {
    let input: StationInput = serde_json::from_str(input_json).map_err(js_error)?;
    let form = StationForm::parse(&input.form).ok_or_else(|| js_error("未知车站形态"))?;
    Ok(StationPlanRequest {
        name: input.name,
        x_m,
        y_m,
        form,
        template_id: input.template_id,
        platform_length_cars: input.platform_length_cars,
        line_capacity: input.line_capacity,
    })
}

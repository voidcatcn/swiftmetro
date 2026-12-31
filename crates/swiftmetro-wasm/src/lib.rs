use std::fmt::Display;

use serde_json::json;
use swiftmetro_core::{GameConfig, GameState, SurfaceKind, WaterKind};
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

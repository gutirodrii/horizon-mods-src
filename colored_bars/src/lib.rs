//! Colored Bars: las barras de armadura y de vida siguen con otros colores al llenarse.
//!
//! - `bars`: qué icono y qué color van en cada hueco (puro).
//! - `hud`: pintarlas.
mod bars;
mod hud;

use mod_api::{
    self, ClientHost, ClientTickPostEvent, Flow, GuiDraw, GuiLayerPostEvent, GuiLayerPreEvent, HealthHudEvent, Hooks,
    Registrar, RegistrationContext, SettingSpec,
};

const LAYER: &str = "minecraft:player_health";

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = r.register_setting(SettingSpec::toggle("armor", "colored_bars.setting.armor", true));
        let _ = r.register_setting(SettingSpec::toggle("health", "colored_bars.setting.health", true));
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        hud::tick(host);
    }

    /// Solo se miran los datos: pintar aquí quitaría el sonido de las burbujas.
    fn health_hud(&self, host: &mut dyn ClientHost, event: &mut HealthHudEvent<'_>) -> Option<Vec<GuiDraw>> {
        hud::prepare(host, event.inputs);
        None
    }

    fn gui_layer_pre(&self, host: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        if event.layer == LAYER && hud::before(host, event.draw) { Flow::Cancel } else { Flow::Continue }
    }

    fn gui_layer_post(&self, _: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        if event.layer == LAYER {
            hud::after(event.draw);
        }
    }
}

//! Magnet Inventory: el «Imán de objetos», que atrae hacia ti los objetos del suelo cercanos.
//! Ver ENCARGO.md.
//!
//! - `config`: jugabilidad (`config/magnet_inventory.toml`): activación, radio, velocidad,
//!   experiencia y sonido. El servidor aplica la suya.
//! - `logic`: la física de la atracción, pura y con tests.
//! - `state`: el interruptor encendido/apagado, guardado en el propio objeto.
//! - Este fichero: el objeto (clic derecho), el tick del servidor que mueve los objetos, y la parte
//!   de cliente (chispas e indicador del HUD, con sus ajustes en Options > Mods).
//!
//! Los objetos solo se *empujan* hacia el jugador (nunca se teletransportan ni se meten en el
//! inventario): la recogida la hace el juego por contacto, con sus retardos y reglas de siempre. Un
//! objeto sin línea de visión (un bloque sólido de por medio) no se atrae, y el agua no estorba.
//!
//! - Datos: `data/magnet_inventory/` (objeto, receta, pestaña creativa).
//! - Arte: `assets/magnet_inventory/` (modelo, textura y textos).
mod config;
mod logic;
mod state;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use mod_api::{
    self, ClientHost, ConfigKind, EntityRef, EquipmentSlot, GameMode, Hand, Hooks, HostSide,
    InteractionResult, ItemKey, ItemPart, ItemStack, LivingRef, ParticleKey, ParticleOptions,
    PlayerRef, PlayerTickPostEvent, Registrar, RegistrationContext, RenderGuiPostEvent, ServerHost,
    SettingSpec, SoundSource, Text, UseItemEvent,
};

pub const MOD_ID: &str = "magnet_inventory";
/// Id del objeto, tal como aparece en `data/` y en la receta.
pub const ITEM_ID: &str = "magnet_inventory:item_magnet";

/// Ajustes de cliente (Options > Mods).
const SETTING_HUD: &str = "hud_indicator";
const SETTING_VISUAL: &str = "visual_effects";

const ORB_ID: &str = "minecraft:experience_orb";
const ITEM_ENTITY_ID: &str = "minecraft:item";

/// Ticks mínimos entre dos tintineos de recogida de un mismo jugador.
const CHIME_GAP: u64 = 3;

#[derive(Default)]
struct Mod {
    /// El objeto, pedido en `register`.
    item: OnceLock<ItemKey>,
    /// La partícula de las chispas, pedida en `register`.
    spark: OnceLock<ParticleKey>,
    /// Ticks del servidor, para espaciar el tintineo.
    ticks: AtomicU64,
    /// Último tick en que sonó el tintineo de cada jugador.
    chimed: Mutex<HashMap<u128, u64>>,
}

/// Cómo se atrae una entidad.
enum Pullable {
    Item(mod_api::ItemEntityRef),
    Orb,
}

/// Las manos que llevan un imán: (alguna lo lleva, alguna está encendida).
fn hands_state(item: ItemKey, stacks: impl IntoIterator<Item = Option<ItemStack>>) -> (bool, bool) {
    let mut held = false;
    let mut on = false;
    for stack in stacks.into_iter().flatten() {
        if stack.item() == item {
            held = true;
            on |= state::is_on(&stack);
        }
    }
    (held, on)
}

impl Mod {
    /// ¿Lleva el jugador un imán activo en alguna mano?
    fn server_active(&self, host: &dyn ServerHost, player: PlayerRef, auto: bool) -> bool {
        let Some(item) = self.item.get().copied() else { return false };
        let living = LivingRef::new(EntityRef::from(player));
        let (held, on) = hands_state(
            item,
            [
                living.equipment(host, EquipmentSlot::MainHand),
                living.equipment(host, EquipmentSlot::OffHand),
            ],
        );
        held && logic::is_active(auto, on)
    }

    /// Un tick del servidor para un jugador: empuja hacia él lo que haya a su alrededor.
    fn pull(&self, host: &mut dyn ServerHost, player: PlayerRef) {
        let cfg = config::current();
        if !self.server_active(&*host, player, cfg.auto_activate) {
            return;
        }
        // Un espectador no recoge nada: tampoco atrae.
        if player.game_mode(&*host) == Some(GameMode::Spectator) {
            return;
        }
        let me = EntityRef::from(player);
        let (Some(pos), Some(level), Some(uuid)) =
            (me.position(&*host), player.level(&*host), me.uuid(host))
        else {
            return;
        };
        let eye = me.eye_position(&*host).unwrap_or([pos[0], pos[1] + 1.6, pos[2]]);
        // Se apunta al cuerpo del jugador, no a sus pies: así el objeto sube un poco y entra en la
        // caja de recogida sin rozar el suelo.
        let target = [pos[0], pos[1] + 0.4, pos[2]];
        let radius = f64::from(cfg.radius);
        let (min, max) = logic::bounds(target, radius);
        let Some(entities) = level.entities_in(&*host, min, max) else { return };

        for entity in entities.into_iter().take(logic::MAX_SCANNED) {
            if entity == me {
                continue;
            }
            let Some(kind) = classify(&*host, entity, cfg.attract_xp) else { continue };
            if let Pullable::Item(item) = &kind {
                let ok = logic::may_pull_item(item.pickup_delay(&*host), item.target(&*host), uuid);
                if !ok {
                    continue;
                }
            }
            let Some(at) = entity.position(&*host) else { continue };
            let dist = logic::distance(at, target);
            if !logic::in_pull_range(dist, radius) {
                continue;
            }
            // Un bloque sólido de por medio: no se atrae (y así no se aplasta contra la pared).
            // El agua no cuenta como obstáculo.
            let from = [at[0], at[1] + 0.15, at[2]];
            let seen = level.line_of_sight(&*host, from, target) == Some(true)
                || level.line_of_sight(&*host, from, eye) == Some(true);
            if !seen {
                continue;
            }
            let current = entity.velocity(&*host).unwrap_or([0.0; 3]);
            let want = logic::desired_velocity(at, target, radius, cfg.speed);
            entity.set_velocity(host, logic::blend(current, want));
        }
    }

    /// Un tick del cliente: chispas discretas sobre los objetos que el imán está atrayendo.
    fn sparks(&self, host: &mut dyn ClientHost, player: PlayerRef) {
        if host.local_player() != Some(player) {
            return;
        }
        let tick = self.ticks.fetch_add(1, Ordering::Relaxed);
        if !logic::sparks_this_tick(tick) || !host.setting_bool(SETTING_VISUAL).unwrap_or(true) {
            return;
        }
        let (Some(key), Some(item)) = (self.spark.get().copied(), self.item.get().copied()) else {
            return;
        };
        let cfg = config::current();
        let stacks = [host.local_held_stack(Hand::Main), host.local_held_stack(Hand::Off)];
        let (held, on) = hands_state(item, stacks);
        if !held || !logic::is_active(cfg.auto_activate, on) {
            return;
        }
        let me = EntityRef::from(player);
        let (Some(pos), Some(level)) = (me.position(&*host), player.level(&*host)) else { return };
        let target = [pos[0], pos[1] + 0.4, pos[2]];
        let radius = f64::from(cfg.radius);
        let (min, max) = logic::bounds(target, radius);
        let Some(entities) = level.entities_in(&*host, min, max) else { return };
        let options = ParticleOptions::simple(key);
        let mut shown = 0;
        for entity in entities.into_iter().take(logic::MAX_SCANNED) {
            if shown >= 6 {
                break;
            }
            let is_item = entity
                .kind(&*host)
                .is_some_and(|kind| kind.id(&*host) == ITEM_ENTITY_ID);
            let Some(at) = entity.position(&*host) else { continue };
            if !is_item || !logic::in_pull_range(logic::distance(at, target), radius) {
                continue;
            }
            // Una chispa que se desliza hacia el jugador, sin llamar la atención.
            let toward = logic::desired_velocity(at, target, radius, 0.04);
            if host.add_particle(&options, [at[0], at[1] + 0.25, at[2]], toward) {
                shown += 1;
            }
        }
    }
}

/// Qué es esta entidad para el imán: un objeto del suelo, un orbe (si se pide) o nada.
fn classify(host: &dyn ServerHost, entity: EntityRef, xp: bool) -> Option<Pullable> {
    if let Some(item) = host.item_entity(entity) {
        return Some(Pullable::Item(item));
    }
    if xp && entity.kind(host).is_some_and(|kind| kind.id(host) == ORB_ID) {
        return Some(Pullable::Orb);
    }
    None
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register_configs(&self, _: HostSide, event: &mut mod_api::RegisterConfigsEvent<'_>) {
        event.configs.push(
            mod_api::Config::new(MOD_ID, ConfigKind::Common, config::DEFAULT_TOML).file(config::FILE),
        );
    }

    fn config_loading(&self, _: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == ConfigKind::Common {
            config::set(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID && event.config.kind == ConfigKind::Common {
            config::set(&event.config.text);
        }
    }

    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let item = r.item_key(ITEM_ID);
        let _ = self.item.set(item);
        r.item_part(item, Magnet);
        let _ = self.spark.set(r.particle_key("minecraft:electric_spark"));
        for (setting, heading) in settings() {
            let key = setting.key.clone();
            if r.register_setting(setting).is_ok() {
                let _ = r.categorize_setting(&key, heading);
            }
        }
    }

    /// Cada tick de cada jugador: el servidor mueve los objetos; el cliente, las chispas.
    fn player_tick_post(&self, host: HostSide, event: &mut PlayerTickPostEvent) {
        match host {
            HostSide::Server(host) => self.pull(host, event.player),
            HostSide::Client(host) => self.sparks(host, event.player),
        }
    }

    /// Cuenta ticks del servidor para espaciar el tintineo.
    fn server_tick(&self, _: &mut dyn ServerHost, _: &mut mod_api::ServerTickEvent) {
        self.ticks.fetch_add(1, Ordering::Relaxed);
    }

    /// Un tintineo suave al recoger algo con el imán activo.
    fn item_picked_up_post(&self, host: &mut dyn ServerHost, event: &mut mod_api::ItemPickedUpPostEvent<'_>) {
        let cfg = config::current();
        if !cfg.pickup_sound {
            return;
        }
        let Some(player) = host.player(event.player) else { return };
        if !self.server_active(&*host, player, cfg.auto_activate) {
            return;
        }
        let now = self.ticks.load(Ordering::Relaxed);
        {
            let mut last = self.chimed.lock().unwrap_or_else(|e| e.into_inner());
            if last.get(&event.player).is_some_and(|t| now.saturating_sub(*t) < CHIME_GAP) {
                return;
            }
            last.insert(event.player, now);
            // El mapa no crece sin fin: se limpia lo antiguo cuando se acumula.
            if last.len() > 64 {
                last.retain(|_, t| now.saturating_sub(*t) < 200);
            }
        }
        let _ = player.play_sound(host, "minecraft:block.amethyst_block.chime", SoundSource::Players, 0.25, 1.4);
    }

    /// El indicador del HUD: una insignia discreta mientras el imán está atrayendo.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !host.setting_bool(SETTING_HUD).unwrap_or(true) {
            return;
        }
        let Some(item) = self.item.get().copied() else { return };
        let cfg = config::current();
        let stacks = [host.local_held_stack(Hand::Main), host.local_held_stack(Hand::Off)];
        let icon = stacks.iter().flatten().find(|s| s.item() == item).cloned();
        let (held, on) = hands_state(item, stacks);
        let Some(icon) = icon else { return };
        if !held || !logic::is_active(cfg.auto_activate, on) {
            return;
        }
        // F3 ocupa las esquinas; la insignia va abajo a la derecha, encima de los subtítulos.
        if !host.native_corner_shown(mod_api::Corner::BottomRight) {
            return;
        }
        let key = if cfg.auto_activate { "magnet_inventory.hud.auto" } else { "magnet_inventory.hud.on" };
        let fallback = format!("Magnet · {} m", cfg.radius);
        let label = translated(host, key, &[&cfg.radius.to_string()], fallback);
        let draw = &mut *event.draw;
        let [w, h] = draw.size();
        let text_w = draw.text_width(&label);
        let (box_w, box_h) = (text_w + 26.0, 20.0);
        let above = match host.hud_layer_bounds("minecraft:subtitle_overlay") {
            Some([_, y, _, _]) => y - 2.0,
            None => h - 4.0,
        };
        let (x, y) = (w - box_w - 4.0, above - box_h);
        draw.fill([x, y, box_w, box_h], 0x6600_0000);
        draw.fill([x, y, 1.0, box_h], 0xFF55_FFFF);
        draw.item_stack(&icon, [x + 3.0, y + 2.0], 16.0);
        draw.text(&label, [x + 22.0, y + 6.0], 0xFFE0_F8F8, true);
    }
}

/// Un texto traducido del mod o, si falla, el de respaldo.
fn translated(host: &dyn ClientHost, key: &str, args: &[&str], fallback: String) -> String {
    let text = Text::translate(key, args.iter().map(|a| Text::literal(*a)).collect());
    host.text_string(&text).unwrap_or(fallback)
}

/// Los ajustes de cliente de Options > Mods: (ajuste, encabezado).
pub fn settings() -> Vec<(SettingSpec, &'static str)> {
    const DISPLAY: &str = "magnet_inventory.category.display";
    vec![
        (
            SettingSpec::toggle(SETTING_HUD, "magnet_inventory.setting.hud_indicator", true)
                .tooltip("magnet_inventory.setting.hud_indicator.tooltip"),
            DISPLAY,
        ),
        (
            SettingSpec::toggle(SETTING_VISUAL, "magnet_inventory.setting.visual_effects", true)
                .tooltip("magnet_inventory.setting.visual_effects.tooltip"),
            DISPLAY,
        ),
    ]
}

/// El comportamiento del imán: clic derecho lo enciende o lo apaga.
struct Magnet;

#[mod_api::horizon_part]
impl ItemPart for Magnet {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        // El cliente solo predice: el servidor es quien cambia el objeto.
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Consume);
        };
        let player = host.player(event.player)?;
        let cfg = config::current();
        if cfg.auto_activate {
            // En modo automático no hay interruptor: solo se avisa.
            let _ = player.action_bar(host, Text::translate("magnet_inventory.msg.auto", Vec::new()));
            return Some(InteractionResult::SuccessServer);
        }
        let slot = match event.hand {
            Hand::Main => EquipmentSlot::MainHand,
            Hand::Off => EquipmentSlot::OffHand,
        };
        let mut stack = event.stack.clone();
        let on = !state::is_on(&stack);
        if state::set_on(&mut stack, on).is_err() {
            return Some(InteractionResult::Fail);
        }
        let living = LivingRef::new(EntityRef::from(player));
        if !matches!(living.set_equipment(host, slot, Some(stack)), Ok(true)) {
            return Some(InteractionResult::Fail);
        }
        let key = if on { "magnet_inventory.msg.on" } else { "magnet_inventory.msg.off" };
        let _ = player.action_bar(host, Text::translate(key, Vec::new()));
        let (sound, pitch) = if on {
            ("minecraft:block.amethyst_block.resonate", 1.6)
        } else {
            ("minecraft:block.amethyst_block.hit", 0.7)
        };
        let _ = player.play_sound(host, sound, SoundSource::Players, 0.6, pitch);
        Some(InteractionResult::SuccessServer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM_JSON: &str = include_str!("../data/magnet_inventory/horizon/item/item_magnet.json");
    const RECIPE_JSON: &str = include_str!("../data/magnet_inventory/recipe/item_magnet.json");
    const TAB_JSON: &str = include_str!("../data/magnet_inventory/horizon/creative_tab/tools.json");
    const MODEL_JSON: &str = include_str!("../assets/magnet_inventory/models/item/item_magnet.json");
    const ITEM_DEF_JSON: &str = include_str!("../assets/magnet_inventory/items/item_magnet.json");
    const LANG_EN: &str = include_str!("../assets/magnet_inventory/lang/en_us.json");
    const LANG_ES: &str = include_str!("../assets/magnet_inventory/lang/es_es.json");

    fn lang_keys(text: &str) -> Vec<String> {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix('"'))
            .filter_map(|rest| rest.split_once("\": \"").map(|(k, _)| k.to_owned()))
            .collect()
    }

    #[test]
    fn item_is_reusable_and_not_stackable() {
        assert!(ITEM_JSON.contains("\"max_stack_size\": 1"), "un imán por casilla");
        assert!(!ITEM_JSON.contains("damage"), "reutilizable: sin durabilidad");
    }

    #[test]
    fn recipe_has_five_iron_one_redstone_one_amethyst() {
        assert!(RECIPE_JSON.contains("\"minecraft:crafting_shaped\""));
        assert!(RECIPE_JSON.contains(&format!("\"{ITEM_ID}\"")));
        let pattern: String = RECIPE_JSON
            .split("\"pattern\"")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .map(|rows| rows.chars().filter(|c| c.is_ascii_uppercase()).collect())
            .unwrap_or_default();
        assert_eq!(pattern.matches('I').count(), 5, "5 lingotes de hierro");
        assert_eq!(pattern.matches('R').count(), 1, "1 polvo de redstone");
        assert_eq!(pattern.matches('A').count(), 1, "1 fragmento de amatista");
        assert_eq!(pattern.len(), 7, "ningún otro ingrediente");
        assert!(RECIPE_JSON.contains("\"I\": \"minecraft:iron_ingot\""));
        assert!(RECIPE_JSON.contains("\"R\": \"minecraft:redstone\""));
        assert!(RECIPE_JSON.contains("\"A\": \"minecraft:amethyst_shard\""));
    }

    #[test]
    fn recipe_rows_are_three_wide() {
        let rows: Vec<&str> = RECIPE_JSON
            .split("\"pattern\"")
            .nth(1)
            .and_then(|rest| rest.split_once('[').and_then(|(_, r)| r.split_once(']')))
            .map(|(rows, _)| rows.split('"').skip(1).step_by(2).collect())
            .unwrap_or_default();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.chars().count() == 3));
    }

    #[test]
    fn assets_point_to_the_item() {
        assert!(ITEM_DEF_JSON.contains("magnet_inventory:item/item_magnet"));
        assert!(MODEL_JSON.contains("magnet_inventory:item/item_magnet"));
        assert!(TAB_JSON.contains(ITEM_ID));
        assert_eq!(ITEM_ID, format!("{MOD_ID}:item_magnet"));
    }

    #[test]
    fn the_texture_is_a_square_png() {
        let png = include_bytes!("../assets/magnet_inventory/textures/item/item_magnet.png");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        assert_eq!(w, h);
        assert!(w == 16 || w == 32, "textura de objeto de {w}x{h}");
    }

    #[test]
    fn both_languages_have_the_same_keys() {
        let (mut en, mut es) = (lang_keys(LANG_EN), lang_keys(LANG_ES));
        en.sort();
        es.sort();
        assert_eq!(en, es);
        assert!(en.len() >= 10);
    }

    #[test]
    fn every_translation_used_by_the_code_exists() {
        let mut needed = vec![
            "item.magnet_inventory.item_magnet".to_owned(),
            "magnet_inventory.msg.on".into(),
            "magnet_inventory.msg.off".into(),
            "magnet_inventory.msg.auto".into(),
            "magnet_inventory.hud.on".into(),
            "magnet_inventory.hud.auto".into(),
        ];
        for (setting, heading) in settings() {
            needed.push(setting.label.clone());
            needed.extend(setting.tooltip.clone());
            needed.push(heading.to_owned());
        }
        for lang in [LANG_EN, LANG_ES] {
            let keys = lang_keys(lang);
            for key in &needed {
                assert!(keys.contains(key), "falta la traducción de {key}");
            }
        }
    }

    #[test]
    fn settings_are_ones_the_game_takes() {
        let all = settings();
        assert!(all.len() >= 2);
        let mut keys: Vec<_> = all.iter().map(|(s, _)| s.key.clone()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all.len(), "sin claves repetidas");
        for (setting, _) in &all {
            assert!(
                setting.key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c)),
                "clave inválida {}",
                setting.key
            );
        }
    }
}

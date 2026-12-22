//! Oniricraft: la cama como portal a un sueño hecho de tu historial reciente. Ver ENCARGO.md.
//!
//! El núcleo jugable: el Inconsciente, el sueño copiado y distorsionado de la zona de la cama, un
//! reparto al azar de anomalías del Registro (criaturas, objetos, estructuras y efectos), la
//! Lucidez, el Nivel de Soñador, las esencias, la Máscara de Morfeo, el Incienso Onírico, el Peso
//! Onírico y el Códice (la pantalla del Diario de Sueños).
pub mod anomaly;
pub mod client;
pub mod codex;
pub mod config;
pub mod dream;
pub mod history;
pub mod journal;
pub mod level;
pub mod lucidity;
pub mod peso;
pub mod plan;
pub mod rng;
pub mod state;
pub mod structures;
pub mod ui;

use mod_api::{
    self, DimensionSettings, Flow, Hooks, HostSide, InteractionResult, ItemPart, RegistrationContext, Registrar, ServerHost, ServerTickPhase,
};

pub const MOD_ID: &str = "oniricraft";

/// Recetas del mod, que se desbloquean al entrar.
const RECIPES: [&str; 3] = ["oniricraft:mascara_morfeo", "oniricraft:incienso_onirico", "oniricraft:diario_suenos"];

#[derive(Default)]
struct Mod;

/// El Diario de Sueños: al usarlo se abre el Códice.
struct Diary;

#[mod_api::horizon_part]
impl ItemPart for Diary {
    fn use_item(&self, host: HostSide, _: &mut mod_api::UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Client(host) = host {
            codex::open(host);
        }
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = dream::PARTICLES.set(dream::Particles {
            end_rod: r.particle_key("minecraft:end_rod"),
            smoke: r.particle_key("minecraft:campfire_cosy_smoke"),
            ash: r.particle_key("minecraft:white_ash"),
            witch: r.particle_key("minecraft:witch"),
        });
        let _ = client::INCENSE.set((r.block_key(dream::INCENSE_BLOCK), r.particle_key("minecraft:smoke")));
        {
            let mut payloads = r.payload_handlers();
            let mut view = payloads.registrar("1");
            let hud = view.play_to_client_typed::<dream::Hud>(mod_api::PayloadId(dream::CH_HUD.into()), |value, _| {
                client::receive(value);
                Ok(())
            });
            let _ = dream::HUD_TOKEN.set(hud);
            let codex = view.play_to_client_typed::<dream::Codex>(mod_api::PayloadId(dream::CH_CODEX.into()), |value, _| {
                codex::receive(value.lines);
                Ok(())
            });
            let _ = dream::CODEX_TOKEN.set(codex);
        }
        let diary = r.item_key(dream::DIARY_ITEM);
        r.item_part(diary, Diary);
        r.register_key_mapping(mod_api::KeyRegistration::new(codex::KEY, codex::KEY_DEFAULT).label(codex::KEY_LABEL));
        r.register_chunk_generator("sueno", dream::DreamGenerator);
        // El sueño: mismas alturas que el Overworld, cielo violáceo y camas que no sirven.
        r.register_dimension(
            "sueno",
            DimensionSettings {
                min_y: -64,
                height: 384,
                logical_height: 384,
                generator: dream::GENERATOR.into(),
                biome: "minecraft:plains".into(),
                ambient_light: 0.15,
                sky_color: Some("#2a1d4a".into()),
                fog_color: Some("#3a2a5c".into()),
                cloud_height: Some(250.0),
                bed_can_sleep: "never".into(),
                bed_can_set_spawn: "never".into(),
                ..Default::default()
            },
        );
    }

    fn register_configs(&self, _: HostSide, event: &mut mod_api::RegisterConfigsEvent<'_>) {
        event.configs.push(mod_api::Config::new(MOD_ID, mod_api::ConfigKind::Common, config::DEFAULT));
    }

    fn config_loading(&self, _: HostSide, event: &mut mod_api::ConfigLoadingEvent<'_>) {
        if event.config.mod_id == MOD_ID {
            config::apply(&event.config.text);
        }
    }

    fn config_reloading(&self, _: HostSide, event: &mut mod_api::ConfigReloadingEvent<'_>) {
        if event.config.mod_id == MOD_ID {
            config::apply(&event.config.text);
        }
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut mod_api::RegisterCommandsEvent<'_>) {
        // Comandos de pruebas (solo operadores).
        for c in ["oniricraft sonar", "oniricraft anomalias", "oniricraft despertar", "oniricraft historial", "oniricraft lucidez <n:integer>", "oniricraft peso <n:integer>"] {
            event.commands.push(mod_api::Command::op(c, 2));
        }
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut mod_api::RunModCommandEvent<'_>) -> Flow {
        let lit: Vec<&str> = event.command.literals.iter().map(String::as_str).collect();
        if lit.first() != Some(&"oniricraft") {
            return Flow::Continue;
        }
        let mod_api::CommandSource::Player { player, .. } = event.source else { return Flow::Cancel };
        let n = match event.command.argument("n") {
            Some(mod_api::CommandArgumentValue::Integer(v)) => Some(*v),
            _ => None,
        };
        dream::command(host, *player, &lit, n);
        Flow::Cancel
    }

    // ── dormir ──

    fn player_bed_enter(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerBedEnterEvent<'_>) -> Flow {
        if dream::on_bed_enter(host, event.player, event.pos) { Flow::Continue } else { Flow::Cancel }
    }

    fn player_deep_sleep(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerDeepSleepEvent<'_>) {
        dream::on_deep_sleep(host, event.player);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut mod_api::ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            dream::server_tick(host);
        }
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLoggedInEvent<'_>) {
        if let Some(player) = host.player(event.player) {
            let _ = player.award_recipes(host, &RECIPES);
        }
        dream::on_login(host, event.player);
    }

    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut mod_api::PlayerLoggedOutEvent<'_>) {
        dream::on_logout(host, event.player);
    }

    // ── el Inconsciente ──

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut mod_api::BreakBlockEvent<'_>) -> Flow {
        // En el sueño no se rompe nada a mano (la Lucidez 4 aún no está en esta entrega).
        if let Some(p) = host.players().acting_player() {
            if dream::in_dream(host, p) {
                return Flow::Cancel;
            }
        }
        let id = event.state.block().id(host);
        dream::record_mined(host, &id);
        Flow::Continue
    }

    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityPlaceEvent) -> Flow {
        let in_dream = event
            .placer
            .and_then(|e| e.level(host))
            .and_then(|l| l.dimension().id(host))
            .is_some_and(|d| dream::is_dream_level(&d));
        if in_dream { Flow::Cancel } else { Flow::Continue }
    }

    fn living_incoming_damage(&self, _: &mut dyn mod_api::LevelRandomHost, event: &mut mod_api::LivingIncomingDamageEvent<'_>) -> Flow {
        dream::record_damage(event.entity, event.container.new_damage());
        Flow::Continue
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDeathEvent<'_>) -> Flow {
        // Morir en el sueño despierta con Peso Onírico: no es una muerte de verdad.
        if dream::on_death(host, event.entity) {
            return Flow::Cancel;
        }
        dream::record_death(host, event.entity, event.kind, event.source.causing);
        Flow::Continue
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDropsEvent<'_>) -> Flow {
        if entity_in_dream(host, event.entity) { Flow::Cancel } else { Flow::Continue }
    }

    fn living_experience_drop(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingExperienceDropEvent<'_>) -> Flow {
        if entity_in_dream(host, event.entity) { Flow::Cancel } else { Flow::Continue }
    }

    fn item_toss(&self, host: &mut dyn ServerHost, event: &mut mod_api::ItemTossEvent) -> Flow {
        match host.player(event.player) {
            Some(p) if dream::in_dream(host, p) => Flow::Cancel,
            _ => Flow::Continue,
        }
    }

    fn mob_spawn_placement_check(&self, _: &dyn mod_api::Host, event: &mut mod_api::MobSpawnPlacementCheckEvent<'_>) {
        // En el sueño solo están los mobs que pone el sueño.
        if dream::is_dream_level(event.dimension) && event.spawner.is_none() {
            *event.result = mod_api::SpawnCheck::Fail;
        }
    }

    /// En el sueño no se usan los bloques (mesas, cofres, puertas, la cama): solo lo que llevas en la mano.
    fn right_click_block(&self, host: HostSide, event: &mut mod_api::RightClickBlockEvent<'_>) -> Flow {
        let dreaming = match &host {
            HostSide::Client(h) => dream::is_dream_level(h.dimension()),
            HostSide::Server(h) => h.player(event.click.player).is_some_and(|p| dream::in_dream(&**h as &dyn mod_api::Host, p)),
        };
        if dreaming {
            *event.use_block = mod_api::TriState::False;
        }
        Flow::Continue
    }

    // ── cliente ──

    fn client_tick_pre(&self, host: &mut dyn mod_api::ClientHost, _: &mut mod_api::ClientTickPreEvent) {
        client::tick(host);
        codex::tick(host);
    }

    /// En el sueño no hay inventario: no se abre.
    fn screen_opening(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenOpeningEvent<'_>) -> Option<mod_api::ScreenOpening> {
        client::blocks_screen(host, event.new).then_some(mod_api::ScreenOpening::Cancel)
    }

    fn screen_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        codex::render(host, event);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        codex::click(host, event)
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
        codex::scroll(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
        codex::key(host, event)
    }

    fn block_animate_tick(&self, host: &mut dyn mod_api::ClientHost, event: &mut mod_api::BlockAnimateTickEvent<'_>) {
        client::incense_smoke(host, event);
    }

    fn gui_render_post(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::GuiRenderPostEvent<'_>) {
        client::draw_hud(host, event.batch);
    }

    fn render_fog(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::RenderFogEvent<'_>) {
        client::fog(host, event.fog_type, event.fog);
    }

    fn compute_fog_color(&self, host: &dyn mod_api::ClientHost, event: &mut mod_api::ComputeFogColorEvent<'_>) {
        client::fog_color(host, event.fog_type, event.rgb);
    }
}

fn entity_in_dream(host: &dyn mod_api::Host, id: u32) -> bool {
    host.entity(id)
        .and_then(|e| e.level(host))
        .and_then(|l| l.dimension().id(host))
        .is_some_and(|d| dream::is_dream_level(&d))
}

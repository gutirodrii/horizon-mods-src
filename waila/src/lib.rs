//! Waila («What Am I Looking At»): una ventanita arriba de la pantalla que dice qué bloque o
//! criatura hay bajo la mira, de qué mod es, su vida, con qué herramienta se pica, cuánto falta
//! para romperlo y, si el servidor también tiene el mod, la energía, los fluidos y los objetos
//! que guarda.
mod client;
mod logic;
mod net;
mod server;

use mod_api::{
    self, ClientHost, ClientTickPreEvent, GuiRenderPostEvent, Hooks, PayloadId, Registrar, RegistrationContext,
    ServerHost, ServerTickEvent, ServerTickPhase, SettingSpec,
};

#[derive(Default)]
struct Mod;

/// Los ajustes de Opciones > Mods > Waila.
fn settings() -> Vec<SettingSpec> {
    let toggle = |key: &str| SettingSpec::toggle(key, format!("waila.setting.{key}"), true)
        .tooltip(format!("waila.setting.{key}.tooltip"));
    vec![
        toggle("enabled"),
        SettingSpec::choice(
            "position",
            "waila.setting.position",
            logic::Placement::KEYS.map(|k| format!("waila.position.{k}")),
            0,
        ),
        toggle("show_mod"),
        toggle("show_health"),
        toggle("show_progress"),
        toggle("show_tool"),
        toggle("show_machine"),
    ]
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        for spec in settings() {
            let _ = r.register_setting(spec);
        }

        let mut names = Vec::new();
        for package in cx.mods().iter() {
            for ns in package.namespaces() {
                names.push((ns.to_owned(), package.name().to_owned()));
            }
        }
        let _ = client::MODS.set(names);

        let mut payloads = r.payload_handlers();
        // Opcionales: el mod funciona igual contra un servidor que no lo tenga.
        let mut view = payloads.registrar("1").optional();
        let request =
            view.play_to_server_typed::<net::Request>(PayloadId(net::REQUEST_CHANNEL.into()), server::handle);
        let info = view.play_to_client_typed::<net::Info>(PayloadId(net::INFO_CHANNEL.into()), |info, _| {
            client::receive(info);
            Ok(())
        });
        let _ = net::REQUEST.set(request);
        let _ = net::INFO.set(info);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            server::run_queued(host);
        }
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        client::tick(host);
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        client::render(host, event.batch, event.gui_hidden);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_are_valid() {
        for spec in super::settings() {
            spec.check().expect("ajuste válido");
        }
    }

    #[test]
    fn every_setting_has_translations() {
        for lang in [include_str!("../assets/waila/lang/en_us.json"), include_str!("../assets/waila/lang/es_es.json")] {
            for key in [
                "waila.setting.enabled",
                "waila.setting.position",
                "waila.position.top_center",
                "waila.position.top_left",
                "waila.position.top_right",
                "waila.setting.show_mod",
                "waila.setting.show_health",
                "waila.setting.show_progress",
                "waila.setting.show_tool",
                "waila.setting.show_machine",
                "waila.breaking",
            ] {
                assert!(lang.contains(&format!("\"{key}\"")), "falta {key}");
            }
        }
    }
}

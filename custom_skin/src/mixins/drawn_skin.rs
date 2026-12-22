fn custom_skin_drawn(game: &Game<'_>, uuid: u128) -> ::core::ops::ControlFlow<(String, bool)> {
    // Una repetición independiente muestra lo que guardó la grabación.
    if game.replay.standalone {
        return ::core::ops::ControlFlow::Continue(());
    }
    let is_local = game.remote.as_ref().is_some_and(|r| r.profile == uuid);
    let Some(skin) = ::mod_custom_skin::drawn_skin(uuid, is_local) else {
        return ::core::ops::ControlFlow::Continue(());
    };
    // Aquí el juego es de solo lectura: si la skin no está en el atlas (o perdió su hueco) se pide,
    // la sube `upload_skins.rs` en el fotograma siguiente y mientras se ve la normal.
    if !game.skin_slots.contains(&skin.location) || !game.gui.atlas.sprites.contains_key(&skin.location) {
        ::mod_custom_skin::state::want_upload(skin.location, skin.rgba);
        return ::core::ops::ControlFlow::Continue(());
    }
    // Marca la skin como dibujada para que conserve su hueco.
    if game.again_skin(&skin.location) {
        ::core::ops::ControlFlow::Break((skin.location, skin.slim))
    } else {
        ::core::ops::ControlFlow::Continue(())
    }
}

fn custom_skin_upload(game: &mut Game<'_>) {
    // Las skins que pidió `drawn_skin.rs`: se suben al atlas antes de volver a resolver los jugadores.
    for (location, rgba) in ::mod_custom_skin::state::take_uploads() {
        game.store_skin(location, rgba.to_vec());
    }
}

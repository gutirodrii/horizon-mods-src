# Build proof

Horizon Launcher native builds of the 19 packages of release `v0.1.0` against Nightly 2026-12-20 (Horizon `c666da0ce8ba97d5542e9d321d40f9df10455e29`, Mixins `e59da9094f0c2fdda6c627fe9eff22dec6a906f0`), on Windows x64. Local paths are replaced in the logs.

- `native-build.log`: build of the 19 packages. It shows 17 of them compiling; `dynamic_light` and `inventory_trash` have no line in it.
- `native-build-dynamic_light-inventory_trash.log`: build of those two release packages in a separate launcher folder with no earlier mod builds, so both are compiled from scratch.
- `native-mods-dynamic_light-inventory_trash.json`: the launcher's record of that second build, with the exact Horizon and Mixins commits. Its `mods[].sha256` values are the launcher's own digests, not the SHA-256 of the `.hmod` files.
- `SHA256SUMS`: SHA-256 of the 19 release packages.

## dynamic_light 0.1.1

- `dynamic_light-0.1.1-native-build.log`: build of `dynamic_light-0.1.1.hmod` (SHA-256 `2d41152d31e4d43a0319c9b4fba59a5da8cbdef173e1f072f42dcda6158e971a`) against the same pins, together with the other release packages. `inventory_trash` has no line because its library was reused from an earlier build.
- `dynamic_light-0.1.1-native-mods.json`: the launcher's record of that build.

## mobs_arena 0.2.1

- `mobs_arena-0.2.1-native-build.log`: build of `mobs_arena-0.2.1.hmod` (SHA-256 `535c137a59123cdd6330bae5785d0dd347ed34cef3ce357ab5b9ce034198dbe0`) on its own against the same pins.
- `mobs_arena-0.2.1-native-mods.json`: the launcher's record of that build.

## better_enchants 0.1.1

- `better_enchants-0.1.1-native-build.log`: build of `better_enchants-0.1.1.hmod` (SHA-256 `0e931f8cb2fb08584a2ebd89e3c8d69c041600a5a0a8f931fb4c14079cffb8f6`) against the same pins, in a test instance together with other mods. Mods without a `Compiling` line were reused from an earlier build.
- `better_enchants-0.1.1-native-mods.json`: the launcher's record of that build.

## colored_bars 0.1.0

- `colored_bars-0.1.0-native-build.log`: build of `colored_bars-0.1.0.hmod` (SHA-256 `3a692b029c94eec0994d6826dcb02f6653c3de57b98e75f3dfe006758b8295f7`) against the same pins, in a test instance together with other mods. Mods without a `Compiling` line were reused from an earlier build.
- `colored_bars-0.1.0-native-mods.json`: the launcher's record of that build.

## world_map_waypoints 0.2.1

- `world_map_waypoints-0.2.1-native-build.log`: build of `world_map_waypoints-0.2.1.hmod` (SHA-256 `29f2bdbf7005a81ad46c1d03b6bfe1330e4def8ca02be41871f754d41edc96f0`) on its own against the same pins.
- `world_map_waypoints-0.2.1-native-mods.json`: the launcher's record of that build.

## tree_feller 0.2.0

- `tree_feller-0.2.0-native-build.log`: build of `tree_feller-0.2.0.hmod` (SHA-256 `f77379380975b315cc2ac397a7f37baac1f5a448058b38bd6433418b18d5be77`) against the same pins, in a test instance together with other mods. Mods without a `Compiling` line were reused from an earlier build.
- `tree_feller-0.2.0-native-mods.json`: the launcher's record of that build.

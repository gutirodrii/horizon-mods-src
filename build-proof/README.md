# Build proof

Horizon Launcher native builds of the 19 packages of release `v0.1.0` against Nightly 2026-12-20 (Horizon `c666da0ce8ba97d5542e9d321d40f9df10455e29`, Mixins `e59da9094f0c2fdda6c627fe9eff22dec6a906f0`), on Windows x64. Local paths are replaced in the logs.

- `native-build.log`: build of the 19 packages. It shows 17 of them compiling; `dynamic_light` and `inventory_trash` have no line in it.
- `native-build-dynamic_light-inventory_trash.log`: build of those two release packages in a separate launcher folder with no earlier mod builds, so both are compiled from scratch.
- `native-mods-dynamic_light-inventory_trash.json`: the launcher's record of that second build, with the exact Horizon and Mixins commits. Its `mods[].sha256` values are the launcher's own digests, not the SHA-256 of the `.hmod` files.
- `SHA256SUMS`: SHA-256 of the 19 release packages.

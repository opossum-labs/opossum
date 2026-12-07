# Material registry

For developers extending OPOSSUM or writing Rust tools against `opossum_registry`:

* **`AssetRegistry<T>`:** Central facade holding `official_loader` / `official_index` and `user_loader` / `user_index`. Lookup methods (`is_official`, `in_user_catalog`, `load`) treat `official` as the primary source of truth by UUID.  
* **Enforced Invariants:**  
  * `publish_to(CatalogSource::User, &mut asset)` rejects any asset whose UUID exists in `official_index`.  
  * `delete_latest_version_from(CatalogSource::Official, id)` always returns an `OpossumError::Registry`.  
  * `prepare_user_draft(id, version)` encapsulates the fork-vs-increment rule (`Official` → new UUID \+ `v0`; `User` → existing UUID \+ `v0`).  
* **Failsafe Git Integration (`RegistrySync`):** Repository operations use pure-Rust `gix` on branch `main`. `open_registry_repo` automatically falls back to `gix::open_opts` with `Options::isolated()` if a user's global or system `.gitconfig` contains syntax errors or platform-specific paths that fail strict parsing.

What the catalogs do for users is described in [Material catalog](../material_catalogue.md).

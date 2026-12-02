pub mod asset;
pub mod coating;
pub mod index;
pub mod loader;
pub mod material;
pub mod registry;
#[cfg(not(target_arch = "wasm32"))]
pub mod sync;

/// Default branch name assumed for registry repositories (`main` avoids legacy `master` defaults).
pub const DEFAULT_BRANCH: &str = "main";

/// Default remote Git repository URL for the shared official OPOSSUM catalog.
pub const DEFAULT_CATALOG_REMOTE_URL: &str = "https://github.com/opossum-labs/opossum_catalog.git";

pub use coating::CoatingAsset;
pub use registry::{AssetRegistry, CatalogSource, OFFICIAL_CATALOG_SUBDIR, USER_CATALOG_SUBDIR};
#[cfg(not(target_arch = "wasm32"))]
pub use sync::{CatalogRole, RegistrySync};

mod changes;
mod file;
mod merge;
mod migrate;
pub(crate) mod overlay;
mod settings;
mod store;

pub use changes::SettingsChanges;
pub use file::{BACKUP_SUFFIX, CONFIG_NAME, ConfigError, ParsedConfig, parse_config, serialize_config};
pub use migrate::{CONFIG_VERSION, MigrationOutcome};
pub use settings::{
    ClockSettings, ColorSetting, Corner, FontSettings, FormatSettings, NtpSettings, PositionSettings, UpdateMode,
    UpdateSettings,
};
pub use store::{ConfigStore, StoreError};

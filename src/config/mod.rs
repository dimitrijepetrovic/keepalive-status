mod model;
mod parser;

pub use model::{ConfigModel, ConfiguredInstance, ConfiguredSyncGroup};
pub use parser::parse_config_file;

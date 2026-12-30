//! Núcleo de DocBridge: detección de entorno y comunicación con el motor Python local.

pub mod batch;
pub mod detect;
pub mod files;
mod process;
pub use batch::*;
pub use files::*;
pub mod models;
pub mod runner;

pub use detect::{
    config_file_path, detect_engine, detect_environment, detect_python, load_config, save_config,
};
pub use models::*;
pub use runner::{open_containing_folder, open_file, EngineError, EngineOutput, EngineRunner};

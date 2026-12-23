//! Launcher backend services ported from `apps/launcher/electron/backend/`.
//!
//! Async (tokio) I/O and network live here; pure parsing/merge logic stays in
//! `industrialis-core` so it can be tested without a runtime.

pub mod accounts;
pub mod console_log;
pub mod config_presets;
pub mod config_profiles;
pub use config_profiles::preview as config_preview;
pub mod fs_utils;
pub mod game_broker;
mod game_capture;
pub mod game_target;
pub mod groups;
pub mod http;
pub mod icons;
pub mod backgrounds;
pub mod install;
pub mod instance_guard;
pub mod instance_ops;
pub mod instance_sync;
pub mod instances;
pub mod java;
pub mod launch;
pub mod launch_config;
pub mod lifecycle;
pub mod migration;
pub mod minecraft_files;
pub mod minecraft_file_search;
pub mod file_actions;
pub mod pack_cache;
pub mod pack_files;
pub mod pack_prep;
pub mod paths;
pub mod prism;
pub mod process_manager;
pub mod profile_owner;
mod profile_store;
pub mod release_updater;
pub mod running_pids;
pub mod settings;

pub mod custom_mods;
pub mod mod_toggles;
pub mod content;
mod content_archive;
pub mod modernity;
pub mod pack_icons;
pub mod modrinth;
pub mod recommended;

pub mod credentials;

pub mod backups;

pub mod backup_manager;
pub mod google_drive;

#[cfg(any(test, target_os = "macos", target_os = "linux"))]
mod credential_unix;
mod component_metadata;
mod native_libraries;

pub mod openvsx;
mod theme_archive;

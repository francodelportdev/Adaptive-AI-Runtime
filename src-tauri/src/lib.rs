mod commands;
mod local_api;
mod picked;

use std::sync::Arc;

use adaptive_runtime_core::{AppPaths, Engine, Event, EventHandler, migrate_old_identifier};
use local_api::LocalApi;
use tauri::{AppHandle, Emitter, Manager, RunEvent};

const STATE_EVENT: &str = "runtime-state";
const LOG_EVENT: &str = "runtime-log";
const INSTALL_EVENT: &str = "backend-install";
const BENCHMARK_EVENT: &str = "benchmark-progress";
const DOWNLOAD_EVENT: &str = "hf-download";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = AppPaths::resolve().expect("error while resolving the app directories");
    // Must run before any window opens, because the webview creates the new data dir.
    // The app still works without the old data, so a failure must not stop it from starting
    if let Err(error) = migrate_old_identifier(&paths) {
        eprintln!("could not migrate data from the old app identifier: {error}");
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            let tokio = tauri::async_runtime::handle().inner().clone();
            let engine = Engine::new(&paths, forward_events(app.handle().clone()), tokio)?;
            engine.clear_interrupted_installs();
            let engine = Arc::new(engine);
            let local_api = LocalApi::new(Arc::clone(&engine));
            app.manage(engine);
            app.manage(local_api);
            app.manage(picked::PickedFiles::default());
            // Starts the API if the user left it on; failures show in Settings
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Some(api) = handle.try_state::<LocalApi>() {
                    api.restart().await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_hardware_info,
            commands::analyze_model,
            commands::analyze_library_model,
            commands::pick_model_file,
            commands::pick_backend_file,
            commands::recommend_plan,
            commands::evaluate_plan,
            commands::get_backend_catalog,
            commands::get_installed_backends,
            commands::install_backend,
            commands::cancel_backend_install,
            commands::set_active_backend,
            commands::uninstall_backend,
            commands::benchmark_threads,
            commands::benchmark_disk,
            commands::compare_backend,
            commands::cancel_benchmark,
            commands::get_backend,
            commands::get_custom_backend_path,
            commands::set_backend_path,
            commands::start_runtime,
            commands::stop_runtime,
            commands::get_runtime_status,
            commands::get_runtime_logs,
            commands::chat_send,
            commands::cancel_chat,
            commands::get_local_api,
            commands::set_local_api,
            commands::list_models,
            commands::remove_model,
            commands::get_model_overviews,
            commands::get_backend_comparisons,
            commands::hf_search,
            commands::hf_quick_plans,
            commands::hf_curated,
            commands::hf_curated_picks,
            commands::get_machine_summary,
            commands::hf_plans,
            commands::hf_download,
            commands::hf_resume,
            commands::hf_cancel_download,
            commands::hf_active_download,
            commands::hf_partial_downloads,
            commands::hf_discard_download,
            commands::get_hf_token_status,
            commands::set_hf_token,
            commands::get_quant_priority,
            commands::set_quant_priority
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| {
        // Never leave llama-server running after the app closes
        if let RunEvent::Exit = event {
            if let Some(api) = app.try_state::<LocalApi>() {
                tauri::async_runtime::block_on(api.stop());
            }
            if let Some(engine) = app.try_state::<Arc<Engine>>() {
                tauri::async_runtime::block_on(engine.shutdown());
            }
        }
    });
}

fn forward_events(app: AppHandle) -> EventHandler {
    Arc::new(move |event| {
        // Emit failures only mean the window is gone
        let _ = match event {
            Event::RuntimeState(status) => app.emit(STATE_EVENT, status),
            Event::RuntimeLog(line) => app.emit(LOG_EVENT, line),
            Event::InstallProgress(progress) => app.emit(INSTALL_EVENT, progress),
            Event::BenchmarkProgress(progress) => app.emit(BENCHMARK_EVENT, progress),
            Event::DownloadProgress(progress) => app.emit(DOWNLOAD_EVENT, progress),
        };
    })
}

#[cfg(test)]
mod tests {
    use adaptive_runtime_core::APP_IDENTIFIER;

    #[test]
    fn core_uses_the_directories_of_this_app() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("json");
        assert_eq!(config["identifier"], APP_IDENTIFIER);
        // Would make Tauri resolve different directories than the core
        assert!(config["app"]["appDirectoriesOverride"].is_null());
    }
}

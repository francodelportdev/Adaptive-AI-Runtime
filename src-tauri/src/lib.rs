mod backends;
mod hardware;
mod migration;
mod model;
mod recommender;
mod runtime;

use tauri::{Manager, RunEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(recommender::ProfileCache::default())
        .manage(runtime::DeviceCache::default())
        .setup(|app| {
            app.manage(runtime::SettingsState::load(app.handle())?);
            app.manage(backends::BackendsState::load(app.handle())?);
            app.manage(runtime::RuntimeManager::new()?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            hardware::get_hardware_info,
            model::analyze_model,
            recommender::recommend_plan,
            recommender::evaluate_plan,
            backends::get_backend_catalog,
            backends::get_installed_backends,
            backends::install_backend,
            backends::cancel_backend_install,
            backends::set_active_backend,
            backends::uninstall_backend,
            runtime::get_backend,
            runtime::get_custom_backend_path,
            runtime::set_backend_path,
            runtime::start_runtime,
            runtime::stop_runtime,
            runtime::get_runtime_status,
            runtime::get_runtime_logs,
            runtime::chat_send,
            runtime::cancel_chat
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // The app still works without the old data, so a failure must not stop it from starting
    if let Err(error) = migration::migrate_old_identifier(app.handle()) {
        eprintln!("could not migrate data from the old app identifier: {error}");
    }

    app.run(|app, event| {
        // Never leave llama-server running after the app closes
        if let RunEvent::Exit = event
            && let Some(manager) = app.try_state::<runtime::RuntimeManager>()
        {
            tauri::async_runtime::block_on(manager.shutdown());
        }
    });
}

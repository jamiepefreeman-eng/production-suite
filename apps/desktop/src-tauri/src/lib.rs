//! Desktop shell. Owns the engine, runs the real-time threads and bridges
//! everything to the React front end.
//!
//! Threads:
//! * **dmx**      — 40 Hz: engine.frame() -> DMX outputs; 20 Hz visualizer frames to the UI
//! * **events**   — engine events -> UI (`engine-event`) and MixerOut -> desk
//! * **mixer**    — 20 Hz keep-alive + desk feedback (`mixer-feedback`)
//! * **viz-in**   — optional Art-Net/sACN listener so the Visualizer can show an external console

mod ai_client;
mod audio;
mod commands;
#[cfg(test)]
mod contract_tests;
mod dmx_net;
mod dmx_out;
mod lyric_follow;
mod midi_link;
mod mixer_link;
mod pco;
mod settings;
mod ccli_window;
mod media_cache;
mod models;
mod shared_sync;
mod song_watch;
mod songs;
mod state;
mod transcribe;
mod usb_dmx;
mod viz_input;
mod windows;

use state::AppState;
use std::sync::Arc;
use suite_core::engine::Event;
use tauri::{Emitter, Manager};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Our own pages asking for cameras / capture cards (video inputs) and video autoplay:
        // allow without a second web-view prompt. The OS still asks once (macOS Privacy › Camera).
        .on_permission_request(|_, kind| {
            use tauri::webview::{PermissionKind, PermissionResponse};
            match kind {
                PermissionKind::Camera | PermissionKind::Microphone | PermissionKind::Autoplay => PermissionResponse::Allow,
                _ => PermissionResponse::Default,
            }
        })
        .setup(|app| {
            let mut settings = settings::Settings::load(app.handle());
            settings.ensure_sacn_cid(app.handle());
            song_watch::restart(app.handle());
            let state = Arc::new(AppState::new(suite_core::demo::demo_show(), settings));
            app.manage(state.clone());

            // Engine events -> UI + mixer.
            let rx = state.bus.subscribe();
            let handle = app.handle().clone();
            let st = state.clone();
            std::thread::Builder::new().name("events".into()).spawn(move || {
                for ev in rx {
                    if let Event::MixerOut { command } = &ev {
                        mixer_link::send(&st, &handle, command);
                    }
                    match &ev {
                        Event::ShowChanged => {
                            dmx_out::rebuild_if_needed(&st);
                            lyric_follow::on_show_changed(&st, &handle);
                        }
                        Event::SlideLive { presentation, slide, .. } => {
                            lyric_follow::on_slide_live(&st, &handle, *presentation, *slide);
                            songs::on_slide_live(&st, &handle, *presentation);
                        }
                        Event::SlideCleared => lyric_follow::on_slide_cleared(&st, &handle),
                        _ => {}
                    }
                    let _ = handle.emit("engine-event", &ev);
                }
            })?;

            state.net.spawn_rx();
            dmx_out::rebuild(&state);
            dmx_out::spawn_loop(state.clone(), app.handle().clone());
            mixer_link::spawn_tick(state.clone(), app.handle().clone());
            midi_link::start(state.clone());
            shared_sync::spawn(state.clone(), app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_show,
            commands::engine_command,
            commands::engine_status,
            commands::effect_presets,
            commands::patch_import_preview,
            midi_link::midi_status,
            lyric_follow::follow_start,
            lyric_follow::follow_stop,
            lyric_follow::follow_status,
            lyric_follow::follow_set_gate,
            lyric_follow::follow_take,
            shared_sync::shared_status,
            shared_sync::shared_set_folder,
            shared_sync::shared_publish,
            shared_sync::shared_add,
            shared_sync::shared_unlink,
            shared_sync::shared_open_folder,
            lyric_follow::follow_record,
            lyric_follow::follow_open_recordings,
            lyric_follow::follow_models,
            lyric_follow::follow_download_model,
            midi_link::midi_connect,
            commands::open_show,
            commands::recent_shows,
            commands::screen_monitors,
            commands::set_screen_monitor,
            windows::open_outputs,
            pco::pco_status,
            pco::pco_sign_in,
            pco::pco_service_types,
            pco::pco_plans,
            pco::pco_plan,
            songs::import_song_files,
            songs::import_song_text,
            songs::parse_song_text,
            songs::build_song,
            songs::open_ccli_site,
            ccli_window::open_ccli_window,
            media_cache::media_strips,
            media_cache::save_media_strip,
            models::import_model,
            songs::open_ccli_report,
            song_watch::song_watch_status,
            song_watch::song_watch_set,
            songs::write_text_file,
            songs::ccli_usage,
            songs::ccli_usage_clear,
            commands::forget_recent_show,
            commands::save_show,
            commands::new_demo_show,
            commands::parse_lyrics,
            commands::patch_warnings,
            commands::list_serial_ports,
            commands::dmx_output_status,
            commands::network_interfaces,
            commands::artnet_discover,
            commands::dmx_output_test,
            commands::dmx_sources,
            viz_input::visualizer_source,
            audio::list_audio_devices,
            mixer_link::mixer_connect,
            mixer_link::mixer_disconnect,
            mixer_link::mixer_status,
            ai_client::ai_build_scene,
            ai_client::ai_rank_media,
            ai_client::ai_status,
            ai_client::set_api_key,
            viz_input::set_visualizer_source,
            windows::list_monitors,
            windows::open_output_window,
            windows::open_module_window,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Production Control")
        .run(|app, event| {
            // Closing the app: tell sACN receivers we've stopped, so another console takes over at once.
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    dmx_out::stop_all(&state);
                }
            }
        });
}

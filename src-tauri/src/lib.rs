mod attachments;
mod backup;
mod memos;
mod prefs;
mod sync;
mod update;
mod vault;
mod windows;

#[cfg(desktop)]
use std::sync::Mutex;
#[cfg(desktop)]
use tauri::menu::{Menu, MenuItem};
#[cfg(desktop)]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
#[cfg(desktop)]
use tauri::{Emitter, RunEvent, WindowEvent, Wry};
use tauri::Manager;
#[cfg(desktop)]
use tauri_plugin_autostart::MacosLauncher;
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, ShortcutState};

/// Voci del menu del tray, per lingua.
#[cfg(desktop)]
fn tray_labels(lang: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    if lang == "en" {
        ("Open New Window", "New Quick Task", "New Note", "Quit")
    } else {
        ("Apri Nuova Finestra", "Nuovo Task Rapido", "Nuova Nota", "Esci")
    }
}

#[cfg(desktop)]
struct TrayItems(Mutex<Option<[MenuItem<Wry>; 4]>>);

fn lang_file(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("lang.txt"))
}

/// Interruttore «Gestore di password», salvato anche su file: la scrittura è immediata, mentre il
/// localStorage della webview può non arrivare su disco se l'app viene chiusa.
fn vault_visible_file(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("vault_visible.txt"))
}

/// `None`: mai salvato.
#[tauri::command]
fn get_vault_visible(app: tauri::AppHandle) -> Option<bool> {
    let s = std::fs::read_to_string(vault_visible_file(&app)?).ok()?;
    match s.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

#[tauri::command]
fn set_vault_visible(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    let p = vault_visible_file(&app).ok_or("NO_DATA_DIR")?;
    std::fs::write(p, if visible { "1" } else { "0" }).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, allow(dead_code))]
fn saved_lang(app: &tauri::AppHandle) -> String {
    lang_file(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| s == "en" || s == "it")
        .unwrap_or_else(|| "it".to_string())
}

/// Il frontend comunica la lingua scelta: aggiorna il menu del tray e la ricorda.
#[tauri::command]
fn set_language(app: tauri::AppHandle, lang: String) {
    let lang = if lang == "en" { "en" } else { "it" };
    if let Some(p) = lang_file(&app) {
        let _ = std::fs::write(p, lang);
    }
    #[cfg(desktop)]
    {
        let (a, b, c, d) = tray_labels(lang);
        if let Some(items) = app.state::<TrayItems>().0.lock().unwrap().as_ref() {
            for (item, text) in items.iter().zip([a, b, c, d]) {
                let _ = item.set_text(text);
            }
        }
    }
}

#[cfg(desktop)]
fn on_window_event_desktop(window: &tauri::Window, event: &WindowEvent) {
            let app = window.app_handle();
            let label = window.label().to_string();
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    windows::capture_geometry(app, &label);
                }
                WindowEvent::Focused(true) => windows::set_last_active(app, &label),
                WindowEvent::Focused(false) => {
                    if label == windows::QUICK_LABEL {
                        let _ = window.hide();
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    if label == windows::QUICK_LABEL {
                        api.prevent_close();
                        let _ = window.hide();
                    } else if windows::is_last_app_window(app, &label) {
                        // ultima finestra: chiede se uscire o restare nella tray
                        api.prevent_close();
                        let _ = window.emit("close-confirm", ());
                    } else if memos::commands::is_editing(&label) {
                        // c'è una nota aperta: la finestra sparisce subito e si distrugge dopo il salvataggio
                        api.prevent_close();
                        let _ = window.hide();
                        let window = window.clone();
                        memos::commands::save_then(app, move || {
                            let _ = window.destroy();
                        });
                    }
                }
                WindowEvent::Destroyed => {
                    memos::commands::forget_editing(&label);
                    windows::forget_window(app, &label);
                }
                _ => {}
            }
}

#[cfg(desktop)]
fn setup_desktop(handle: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
            // --- System tray ---------------------------------------------------
            let (l_new, l_quick, l_note, l_quit) = tray_labels(&saved_lang(handle));
            let m_new = MenuItem::with_id(handle, "new_window", l_new, true, None::<&str>)?;
            let m_quick = MenuItem::with_id(handle, "quick_task", l_quick, true, None::<&str>)?;
            let m_note = MenuItem::with_id(handle, "new_note", l_note, true, None::<&str>)?;
            let m_quit = MenuItem::with_id(handle, "quit", l_quit, true, None::<&str>)?;
            let menu = Menu::with_items(handle, &[&m_new, &m_quick, &m_note, &m_quit])?;
            *handle.state::<TrayItems>().0.lock().unwrap() = Some([m_new.clone(), m_quick.clone(), m_note.clone(), m_quit.clone()]);

            let mut tray = TrayIconBuilder::with_id("toodly-tray")
                .tooltip("toodly")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "new_window" => windows::spawn_new_window(app, None),
                    "quick_task" => windows::show_quick(app),
                    "new_note" => windows::new_note(app),
                    "quit" => windows::quit(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        windows::restore_last_active_or_main(tray.app_handle());
                    }
                });
            if let Some(icon) = handle.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(handle)?;

            // --- Scorciatoia globale (Quick Add) -------------------------------
            let combo = if cfg!(target_os = "macos") {
                "Command+Shift+Space"
            } else {
                "Control+Shift+Space"
            };
            let note = if cfg!(target_os = "macos") { "Command+Alt+N" } else { "Control+Alt+N" };
            for combo in [combo, note] {
                if let Err(e) = handle.global_shortcut().register(combo) {
                    eprintln!("[toodly] impossibile registrare la scorciatoia globale {combo}: {e}");
                }
            }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let launched_by_autostart = std::env::args().any(|a| a == "--autostart");

    #[cfg_attr(mobile, allow(unused_mut))]
    let mut builder = tauri::Builder::default();

    // Plugin solo desktop. Il single-instance deve essere il primo: una seconda istanza porta in primo piano la prima.
    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                windows::restore_last_active_or_main(app);
            }))
            .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--autostart"])))
            .plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(|app, shortcut, event| {
                        if event.state == ShortcutState::Pressed {
                            if shortcut.key == Code::KeyN {
                                windows::new_note(app);
                            } else {
                                windows::show_quick(app);
                            }
                        }
                    })
                    .build(),
            )
            // aggiornamenti firmati: non contatta nulla finché l'utente non lo chiede (src/update.rs)
            .plugin(tauri_plugin_updater::Builder::new().build())
            .manage(TrayItems(Mutex::new(None)));
    }

    // solo mobile: lettura del QR di abbinamento con la fotocamera
    #[cfg(mobile)]
    {
        builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    }

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            // Lo schema è gestito dal frontend (src/lib/schema.ts) perché ogni finestra
            // ha un proprio file database con nome dinamico.
            tauri_plugin_sql::Builder::default().build(),
        )
        .manage(windows::AppState::default())
        .manage(vault::commands::VaultState::default())
        .invoke_handler(tauri::generate_handler![
            windows::open_window,
            windows::report_route,
            windows::window_ready,
            windows::window_sidebar,
            windows::set_sidebar_width,
            windows::hide_quick,
            windows::take_new_note,
            windows::quit_app,
            windows::close_choice,
            windows::list_windows,
            windows::list_datasets,
            windows::create_dataset,
            windows::rename_dataset,
            windows::remove_dataset,
            windows::window_dataset,
            windows::assign_dataset,
            windows::replace_layout,
            backup::export_zip,
            backup::restore_backup_vault,
            backup::folder_exists,
            backup::prune_backups,
            backup::read_backup,
            backup::extract_attachments,
            set_language,
            update::update_check,
            update::update_install,
            get_vault_visible,
            set_vault_visible,
            prefs::get_local_pref,
            prefs::set_local_pref,
            prefs::clear_local_prefs,
            memos::commands::memos_list,
            memos::commands::memo_get,
            memos::commands::memo_save,
            memos::commands::memo_trash,
            memos::commands::memo_restore,
            memos::commands::memo_purge,
            memos::commands::memo_resolve,
            memos::commands::memos_dump,
            memos::commands::memos_load,
            memos::commands::memos_wipe,
            memos::commands::memo_editing,
            attachments::add_attachment,
            attachments::delete_attachment_file,
            attachments::delete_task_attachments,
            attachments::open_attachment,
            attachments::open_external,
            attachments::save_text_file,
            attachments::save_data_url,
            attachments::read_attachment,
            vault::commands::vault_status,
            vault::commands::vault_discard,
            vault::commands::vault_configure,
            vault::commands::vault_touch,
            vault::commands::vault_create,
            vault::commands::vault_unlock,
            vault::commands::vault_unlock_recovery,
            vault::commands::vault_lock,
            vault::commands::vault_change_password,
            vault::commands::vault_set_recovery,
            vault::commands::vault_list,
            vault::commands::vault_get,
            vault::commands::vault_audit,
            vault::commands::vault_save,
            vault::commands::vault_delete,
            vault::commands::vault_overwritten_list,
            vault::commands::vault_overwritten_restore,
            vault::commands::vault_overwritten_discard,
            vault::commands::vault_totp,
            vault::commands::vault_copy,
            vault::commands::vault_generate,
            vault::commands::vault_passphrase,
            vault::commands::vault_parse_otpauth,
            vault::commands::vault_open_url,
            vault::commands::vault_export_csv,
            vault::commands::vault_import_csv,
            vault::commands::vault_backup,
            vault::commands::vault_restore,
            sync::commands::sync_status,
            sync::commands::sync_set_server,
            sync::commands::sync_pairing_start,
            sync::commands::sync_pairing_cancel,
            sync::commands::sync_pair,
            sync::commands::sync_now,
            sync::commands::sync_ping,
            sync::commands::sync_forget_peer,
            sync::commands::sync_forget_remote,
            sync::commands::sync_set_device_name,
            sync::commands::sync_set_vault,
            sync::commands::sync_prepare,
            sync::commands::news_list,
            sync::commands::news_seen,
            sync::commands::news_clear,
        ])
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            on_window_event_desktop(window, event);
            #[cfg(mobile)]
            let _ = (window, event);
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            #[cfg(desktop)]
            setup_desktop(&handle)?;

            // --- Finestre: ripristino dello stato salvato ----------------------
            vault::commands::start_idle_watcher(handle.clone());
            windows::init_datasets(&handle);
            sync::commands::init(&handle);
            windows::create_quick_window(&handle);
            windows::restore_windows(&handle, launched_by_autostart);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("errore durante l'avvio di toodly")
        .run(|_app, event| {
            #[cfg(desktop)]
            if let RunEvent::ExitRequested { code, api, .. } = event {
                // code == None: chiusa l'ultima finestra -> restiamo nel tray.
                // code == Some(_): uscita esplicita (menu "Esci").
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            #[cfg(mobile)]
            let _ = event;
        });
}

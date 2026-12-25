//! The tray icon, whose menu starts any agent of any account.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::commands::{Overview, start_agent};

const ID: &str = "multidock";
const SHOW: &str = "show";
const QUIT: &str = "quit";
/// Between an agent and an account in a menu item's ID. Agent IDs can't contain it.
const START: char = '/';

/// Account names and their agents (ID and name), as the menu shows them.
type Entries = Vec<(String, Vec<(String, String)>)>;

#[derive(Default)]
struct Shown(Mutex<Entries>);

/// Without a tray, the window closes the app as usual.
pub fn create(app: &AppHandle) {
    app.manage(Shown::default());
    // On Linux the tray library panics when a system package is missing.
    let built = catch_unwind(AssertUnwindSafe(|| {
        let mut builder = TrayIconBuilder::with_id(ID)
            .menu(&menu(app, &Vec::new())?)
            .tooltip("Multidock")
            .on_menu_event(|app, event| clicked(app, event.id().as_ref()));
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)
    }));
    match built {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => eprintln!("multidock: No tray icon: {error}"),
        Err(_) => eprintln!("multidock: No tray icon. Install libayatana-appindicator to get one."),
    }
}

pub fn exists(app: &AppHandle) -> bool {
    app.tray_by_id(ID).is_some()
}

/// Rebuilds the menu when accounts or agents have changed.
pub fn update(app: &AppHandle, overview: &Overview) {
    let entries: Entries = overview
        .accounts
        .iter()
        .map(|view| {
            let agents = overview
                .agents
                .iter()
                .filter(|agent| agent.problem.is_none() && view.account.agents.contains(&agent.id));
            let agents = agents.map(|agent| (agent.id.clone(), agent.name.clone())).collect();
            (view.account.name.clone(), agents)
        })
        .collect();
    let shown = app.state::<Shown>();
    let mut shown = shown.0.lock().unwrap_or_else(|error| error.into_inner());
    if *shown == entries {
        return;
    }
    if let Some(tray) = app.tray_by_id(ID)
        && let Ok(menu) = menu(app, &entries)
        && tray.set_menu(Some(menu)).is_ok()
    {
        *shown = entries;
    }
}

fn menu(app: &AppHandle, entries: &Entries) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for (account, agents) in entries {
        let mut submenu = SubmenuBuilder::new(app, account);
        for (id, name) in agents {
            submenu = submenu.text(format!("{id}{START}{account}"), format!("Start {name}"));
        }
        if agents.is_empty() {
            submenu = submenu.item(&MenuItemBuilder::new("No agents").enabled(false).build(app)?);
        }
        menu = menu.item(&submenu.build()?);
    }
    if !entries.is_empty() {
        menu = menu.separator();
    }
    menu.text(SHOW, "Open Multidock").text(QUIT, "Quit").build()
}

fn clicked(app: &AppHandle, id: &str) {
    match id {
        SHOW => show_window(app),
        QUIT => app.exit(0),
        _ => {
            let Some((agent, account)) = id.split_once(START) else { return };
            let (app, agent, account) = (app.clone(), agent.to_string(), account.to_string());
            std::thread::spawn(move || {
                if let Err(message) = start_agent(&app, &agent, &account, false) {
                    show_window(&app);
                    let _ = app.emit("failed", message);
                }
            });
        }
    }
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

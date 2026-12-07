use crate::{
    components::*,
    editor::EditorSection,
    icons,
    state::{LibraryFilter, Overlay, Screen, State},
};
use rune::{El, Key, KeyEvent, Tx, col, el, row};
use rune_kit::{Combobox, ComboboxOption, Kit, Menu, MenuItem};
use startpoint_sdk::*;

#[derive(Clone, Copy)]
enum Action {
    Recents,
    Library,
    Activity,
    Settings,
    Customize,
    Add,
    Refresh,
    Metadata,
    Hidden,
    Play,
    Details,
    Artwork,
    Launch,
    Journal,
    Favourite,
    ComponentEffects,
}

fn actions(state: &State) -> Vec<(&'static str, Action)> {
    let mut actions = vec![
        ("Go to Recents", Action::Recents),
        ("Go to Library", Action::Library),
        ("Go to Activity", Action::Activity),
        ("Settings", Action::Settings),
        ("Customize appearance", Action::Customize),
        ("Add a game", Action::Add),
        ("Refresh installed games", Action::Refresh),
        (
            "Refresh metadata and missing artwork for all games",
            Action::Metadata,
        ),
        ("Show hidden games", Action::Hidden),
    ];
    if state.developer_tools {
        actions.push(("Developer: Component effects", Action::ComponentEffects));
    }
    if state.selected_game().is_some() {
        actions.extend([
            ("Play selected game", Action::Play),
            ("Edit game details", Action::Details),
            ("Manage artwork", Action::Artwork),
            ("Launch settings", Action::Launch),
            ("Open journal", Action::Journal),
            ("Toggle favourite", Action::Favourite),
        ]);
    }
    let query = state.command_search.search().text.trim().to_lowercase();
    actions.retain(|(label, _)| query.is_empty() || label.to_lowercase().contains(&query));
    actions
}

fn perform(state: &mut State, action: Action) {
    state.close_overlay();
    match action {
        Action::Recents => state.navigate(Screen::Recents),
        Action::Library => state.navigate(Screen::Library),
        Action::Activity => state.navigate(Screen::Activity),
        Action::Settings => state.navigate(Screen::Settings),
        Action::ComponentEffects => state.navigate(Screen::ComponentEffects),
        Action::Customize => state.show_overlay(Overlay::Customize),
        Action::Add => {
            state.manual = crate::editor::ManualDraft::default();
            state.show_overlay(Overlay::AddGame);
        }
        Action::Refresh => {
            state.submit(Command::RefreshLibrary);
        }
        Action::Metadata => {
            if !state.headless {
                state.submit(Command::RefreshMetadata);
            }
        }
        Action::Hidden => state.set_filter(LibraryFilter::Hidden),
        Action::Play => state.launch_selected(),
        Action::Favourite => state.toggle_favourite(),
        Action::Details | Action::Artwork | Action::Launch | Action::Journal => {
            if let Some(game) = state.selected_game() {
                let section = match action {
                    Action::Artwork => EditorSection::Artwork,
                    Action::Launch => EditorSection::Launch,
                    Action::Journal => EditorSection::Journal,
                    _ => EditorSection::Details,
                };
                state.open_editor(game.id.clone(), section);
            }
        }
    }
}

#[derive(Clone)]
enum CommandEntry {
    Game(GameId),
    Action(&'static str, Action),
}

fn entries(state: &State) -> Vec<CommandEntry> {
    let query = state.command_search.search().text.trim().to_lowercase();
    let mut results: Vec<_> = state
        .snapshot
        .games
        .iter()
        .filter(|game| {
            game.available
                && !game.hidden
                && (query.is_empty() || game.title().to_lowercase().contains(&query))
        })
        .take(if query.is_empty() { 4 } else { 20 })
        .map(|game| CommandEntry::Game(game.id.clone()))
        .collect();
    results.extend(
        actions(state)
            .into_iter()
            .map(|(title, action)| CommandEntry::Action(title, action)),
    );
    results
}

fn choose(state: &mut State, entry: CommandEntry, tx: &mut Tx) {
    tx.instant();
    match entry {
        CommandEntry::Action(_, action) => perform(state, action),
        CommandEntry::Game(id) => {
            state.close_overlay();
            state.set_filter(LibraryFilter::All);
            state.select(id.clone());
            state.refresh_library_order();
            state.reveal_game(&id, tx);
        }
    }
}

pub fn capture_escape(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if state.overlay != Overlay::Commands
        || event.key != Key::Escape
        || state.command_search.search().preedit().is_some()
    {
        return false;
    }
    if !tx.key_repeat() {
        if state.command_search.search().text.is_empty() {
            state.close_overlay();
            tx.focus("search", true);
        } else {
            state.command_search.search_mut().clear();
            state.command_search.step(rune_kit::ComboboxEvent::Edited);
            state.update_images();
        }
    }
    true
}

pub fn overlay(state: &State, kit: &Kit, size: [f32; 2], layers: &mut Vec<El>) {
    let mut options = Vec::new();
    let mut commands = std::collections::BTreeMap::new();
    let mut artwork = std::collections::BTreeMap::new();
    for entry in entries(state) {
        let option = match &entry {
            CommandEntry::Game(id) => {
                let Some(game) = state.game(id) else { continue };
                let key = format!("game-{}", id.0);
                if let Some(image) = game
                    .artwork
                    .get(&ArtworkKind::Cover)
                    .and_then(|asset| state.images.get(&asset.thumbnail_path))
                {
                    artwork.insert(key.clone(), image.clone());
                }
                ComboboxOption::new(key, game.title()).detail("Open in Library")
            }
            CommandEntry::Action(title, _) => {
                ComboboxOption::new(format!("action-{title}"), *title).detail("Application command")
            }
        };
        commands.insert(option.id.clone(), entry);
        options.push(option);
    }
    let width = 640.0_f32.min(size[0] - 48.0);
    let mut popup = Vec::new();
    let mut anchor = el().size(width, 1.0);
    if state.command_pointer {
        anchor = anchor.matched("command-surface");
    }
    let trigger = Combobox::new(
        "command-panel",
        &state.command_search,
        &options,
        |s: &mut State| &mut s.command_search,
    )
    .label("Games and commands")
    .search_label("Search games and commands")
    .search_placeholder("Search games or run a command…")
    .external_filter(true)
    .show_check(false)
    .trigger(anchor)
    .placement(rune_kit::Placement::BottomStart)
    .menu_width(width)
    .max_height((size[1] - 240.0).clamp(120.0, 360.0))
    .empty_message("No matching games or commands")
    .option_leading(move |option| {
        artwork.get(&option.id).map(|image| {
            el().pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
                .size(24.0, 32.0)
                .radius(3.0)
        })
    })
    .footer(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .padding(8.0)
            .child(hint("↑ ↓ Navigate · Enter to open", kit))
            .child(button("Close").on_press(|s| s.close_overlay()).build(kit)),
    )
    .on_search_change(|s, _, _| s.update_images())
    .on_choose(move |s, id, tx| {
        if let Some(entry) = commands.get(id) {
            choose(s, entry.clone(), tx);
        }
    })
    .build(kit, &mut popup);
    layers.push(
        el().key("command-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(kit.c.scrim)
            .on_press(|s: &mut State| s.close_overlay()),
    );
    layers.push(trigger.absolute((size[0] - width) * 0.5, (size[1] - 440.0).max(64.0) * 0.5));
    layers.append(&mut popup);
}

pub fn notifications(state: &State, kit: &Kit) -> El {
    let visible: Vec<_> = state
        .snapshot
        .jobs
        .iter()
        .rev()
        .filter(|job| !state.dismissed_notifications.contains(&job.id))
        .collect();
    let mut content = col().w_full().gap(16.0).child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(eyebrow("RECENT OPERATIONS", kit))
            .child(
                button("Clear completed")
                    .disabled(!visible.iter().any(|job| !job.state.active()))
                    .on_press(|s: &mut State| {
                        s.dismissed_notifications.extend(
                            s.snapshot
                                .jobs
                                .iter()
                                .filter(|job| !job.state.active())
                                .map(|job| job.id),
                        );
                        s.dismissed_notifications.sort_unstable();
                        s.dismissed_notifications.dedup();
                        s.error = None;
                    })
                    .build(kit)
                    .key("notifications-clear"),
            ),
    );
    #[cfg(feature = "self-update")]
    if state.updater.notification_status().is_some() {
        content = col()
            .w_full()
            .gap(16.0)
            .child(section("Startpoint update", kit).child(crate::updater::settings(state, kit)))
            .child(divider(kit))
            .child(content);
    }
    for job in &visible {
        let id = job.id;
        let mut entry = col()
            .w_full()
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .child(
                        label(&job.label, 13.0, 500.0, kit)
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap(),
                    )
                    .child(
                        toolbar_icon(kit.glyph.close, "Dismiss notification", kit)
                            .disabled(job.state.active())
                            .on_press(move |s: &mut State| {
                                s.dismissed_notifications.push(id);
                                if s.last_job == Some(id) {
                                    s.error = None;
                                }
                            })
                            .key(format!("notification-dismiss-{id}")),
                    ),
            )
            .child(hint(format!("{:?}", job.state), kit));
        if let Some(error) = &job.error {
            entry = entry.child(hint(error, kit));
        }
        if job.state.active() {
            entry = entry.child(
                button("Cancel operation")
                    .on_press(move |s: &mut State| s.api.cancel(id))
                    .build(kit),
            );
        }
        content = content.child(entry);
    }
    if visible.is_empty() {
        content = content.child(hint("You’re all caught up.", kit));
    }
    content
}

pub fn context_menu(state: &State, kit: &Kit, layers: &mut Vec<El>) {
    let Some((id, point)) = &state.context else {
        return;
    };
    let Some(game) = state.game(id) else {
        return;
    };
    let play = id.clone();
    let favourite = id.clone();
    let completed = id.clone();
    let hidden = id.clone();
    let directory = game.install_directory.clone();
    let mut menu = Menu::new("game-context")
        .min_width(240.0)
        .trigger(el())
        .open(true)
        .at(point.x, point.y)
        .on_close(|s: &mut State| s.context = None)
        .item(
            MenuItem::new("Play")
                .icon(&icons::PLAY)
                .disabled(!game.available || game.hidden)
                .on_select(move |s: &mut State| {
                    s.context = None;
                    s.launch(play.clone());
                }),
        )
        .item(
            MenuItem::new(if game.favourite {
                "Remove favourite"
            } else {
                "Add favourite"
            })
            .icon(&icons::FAVOURITE)
            .on_select(move |s: &mut State| {
                s.context = None;
                if let Some(game) = s.game(&favourite) {
                    s.submit(Command::SetFavourite {
                        game_id: favourite.clone(),
                        favourite: !game.favourite,
                    });
                }
            }),
        )
        .separator();
    for (title, section) in [
        ("Details…", EditorSection::Details),
        ("Artwork…", EditorSection::Artwork),
        ("Launch settings…", EditorSection::Launch),
        ("Journal…", EditorSection::Journal),
    ] {
        let id = id.clone();
        let icon = match section {
            EditorSection::Details => &icons::SETTINGS,
            EditorSection::Artwork => &icons::GRID,
            EditorSection::Launch => &icons::PLAY,
            EditorSection::Journal => &icons::PEN,
        };
        menu = menu.item(
            MenuItem::new(title)
                .icon(icon)
                .on_select(move |s: &mut State| {
                    s.context = None;
                    s.open_editor(id.clone(), section);
                }),
        );
    }
    menu = menu
        .separator()
        .item(
            MenuItem::new(if game.completed {
                "Mark unfinished"
            } else {
                "Mark completed"
            })
            .icon(kit.glyph.check)
            .on_select(move |s: &mut State| {
                s.context = None;
                if let Some(game) = s.game(&completed) {
                    s.submit(Command::SetGameProgress {
                        game_id: completed.clone(),
                        collections: game.collections.clone(),
                        completed: !game.completed,
                    });
                }
            }),
        )
        .item(
            MenuItem::new(if game.hidden {
                "Unhide game"
            } else {
                "Hide game"
            })
            .icon(if game.hidden {
                kit.glyph.eye
            } else {
                kit.glyph.eye_off
            })
            .on_select(move |s: &mut State| {
                s.context = None;
                if let Some(game) = s.game(&hidden) {
                    s.submit(Command::SetHidden {
                        game_id: hidden.clone(),
                        hidden: !game.hidden,
                    });
                }
            }),
        )
        .item(
            MenuItem::new("Open install directory")
                .icon(&icons::FOLDER)
                .disabled(state.headless || game.install_directory.as_os_str().is_empty())
                .on_select(move |s: &mut State| {
                    s.context = None;
                    s.open_path(directory.clone());
                }),
        );
    if game.provider_id == "manual" {
        let id = id.clone();
        menu = menu.separator().item(
            MenuItem::new("Remove manual game…")
                .icon(&icons::TRASH)
                .danger(true)
                .on_select(move |s: &mut State| {
                    s.context = None;
                    s.confirm(
                        "Remove game?",
                        "Remove this game from Startpoint. Installed files will not be deleted.",
                        Command::RemoveManualGame {
                            game_id: id.clone(),
                        },
                    );
                }),
        );
    }
    let _ = menu.build(kit, layers);
}

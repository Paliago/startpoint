use crate::state::{State, application_paths};
use rune::{App, Tx, WindowPlacement, prefs::Prefs};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct SavedPlacement {
    position: (i32, i32),
    content_size: (u32, u32),
    scale: f64,
    maximized: bool,
    full_screen: bool,
    restore: Option<((i32, i32), (u32, u32))>,
}

pub fn configure(mut app: App<State>, example: bool) -> App<State> {
    if let Ok(paths) = application_paths(example)
        && let Some(saved) =
            Prefs::at(paths.data_directory.join("window.json")).get::<SavedPlacement>("placement")
        && saved.scale.is_finite()
        && saved.scale > 0.0
        && saved.content_size.0 > 0
        && saved.content_size.1 > 0
    {
        app = app.window_placement(WindowPlacement {
            position: saved.position,
            content_size: saved.content_size,
            scale: saved.scale,
            maximized: saved.maximized,
            full_screen: saved.full_screen,
            restore: saved.restore,
            ..Default::default()
        });
    }
    app.on_placement(|state, placement, _| {
        if !placement.minimized {
            state.window_placement = Some(placement);
        }
        false
    })
    .on_close(save)
    .on_quit(save)
}

fn save(state: &mut State, _: &mut Tx) {
    let Some(p) = state.window_placement.take() else {
        return;
    };
    let saved = SavedPlacement {
        position: p.position,
        content_size: p.content_size,
        scale: p.scale,
        maximized: p.maximized,
        full_screen: p.full_screen,
        restore: p.restore,
    };
    if let Err(error) =
        Prefs::at(state.snapshot.paths.data_directory.join("window.json")).set("placement", &saved)
    {
        log::warn!("Could not save window placement: {error}");
    }
}

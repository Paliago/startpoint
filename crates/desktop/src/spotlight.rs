use crate::state::{HostEvent, LibraryFilter, State};
use rune::{SpotlightItem, Tx, prefs::Prefs};
use startpoint_sdk::{Game, GameId};
use std::sync::{Arc, Weak};

const DOMAIN: &str = "startpoint.games";

#[derive(Default)]
pub struct LibraryIndex {
    preference: Option<bool>,
    observed: Weak<Vec<Game>>,
    indexed: Option<Vec<(GameId, String)>>,
    pending_open: Option<GameId>,
}

impl LibraryIndex {
    pub fn load(interactive: bool) -> Self {
        let preference = interactive
            .then(|| Prefs::open(crate::branding::APP_ID).get("spotlight"))
            .flatten();
        Self {
            preference,
            ..Self::default()
        }
    }

    pub fn enabled(&self) -> bool {
        self.preference == Some(true)
    }
}

pub fn toggle(state: &mut State) {
    if state.example || state.headless {
        return;
    }
    let enabled = !state.spotlight.enabled();
    if let Err(error) = Prefs::open(crate::branding::APP_ID).set("spotlight", &enabled) {
        state.error = Some(error.to_string());
        return;
    }
    state.spotlight.preference = Some(enabled);
    state.spotlight.observed = Weak::new();
    state.spotlight.indexed = None;
    sync(state);
}

pub fn sync(state: &mut State) {
    if state.example
        || state.headless
        || !state.snapshot.ready
        || state.spotlight.preference.is_none()
    {
        return;
    }
    let games = &state.snapshot.games;
    if state.spotlight.observed.ptr_eq(&Arc::downgrade(games)) {
        return;
    }
    state.spotlight.observed = Arc::downgrade(games);
    let entries: Vec<_> = if state.spotlight.enabled() {
        games
            .iter()
            .filter(|game| game.available && !game.hidden)
            .map(|game| (game.id.clone(), game.title().to_owned()))
            .collect()
    } else {
        Vec::new()
    };
    if state.spotlight.indexed.as_ref() == Some(&entries) {
        return;
    }
    let items: Vec<_> = entries
        .iter()
        .map(|(id, title)| SpotlightItem::new(&id.0, title))
        .collect();
    let sender = state.host_sender.clone();
    let wake = state.wake.clone();
    match rune::spotlight_replace_domain_then(DOMAIN, &items, move |result| {
        if let Err(error) = result {
            let _ = sender.try_send(HostEvent::Result(Err(format!("Spotlight index: {error}"))));
            if let Some(wake) = wake {
                wake();
            }
        }
    }) {
        Ok(()) => state.spotlight.indexed = Some(entries),
        Err(error) => state.error = Some(format!("Spotlight index: {error}")),
    }
}

pub fn open(state: &mut State, id: String, tx: &mut Tx) {
    if !state.example && !state.headless && state.spotlight.enabled() {
        state.spotlight.pending_open = Some(GameId(id));
        reveal(state, tx);
    }
}

pub fn reveal(state: &mut State, tx: &mut Tx) -> bool {
    if !state.snapshot.ready {
        return false;
    }
    let Some(id) = state.spotlight.pending_open.take() else {
        return false;
    };
    if state
        .game(&id)
        .is_some_and(|game| game.available && !game.hidden)
    {
        state.close_overlay();
        state.set_filter(LibraryFilter::All);
        state.select(id.clone());
        state.refresh_library_order();
        state.reveal_game(&id, tx);
    } else {
        state.error = Some("This Spotlight result is no longer in the visible library.".into());
    }
    true
}

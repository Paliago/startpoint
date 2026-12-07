use crate::{components::*, state::State};
use rune::{El, FileDialogOptions, TextEdit, col, el, row};
use rune_kit::{Kit, SegmentedControl};
use startpoint_sdk::*;

struct PendingRequest {
    job: JobId,
}

enum Request<T> {
    Empty,
    Pending(PendingRequest),
    Received(T),
}

impl PendingRequest {
    fn receive<T>(&self, job: JobId, value: T) -> Option<Request<T>> {
        (self.job == job).then_some(Request::Received(value))
    }
}

impl<T> Request<T> {
    fn submitted(job: Option<JobId>) -> Self {
        match job {
            Some(job) => Self::Pending(PendingRequest { job }),
            None => Self::Empty,
        }
    }

    fn pending_job(&self) -> Option<JobId> {
        match self {
            Self::Pending(request) => Some(request.job),
            _ => None,
        }
    }

    fn receive(&mut self, job: JobId, value: T) {
        if let Self::Pending(request) = self
            && let Some(received) = request.receive(job, value)
        {
            *self = received;
        }
    }
}

struct ArtworkPage {
    images: Vec<ArtworkCandidate>,
    has_more: bool,
}

pub struct ArtworkBrowser {
    pub kind: ArtworkKind,
    pub online: bool,
    pub identifying: bool,
    pub query: TextEdit,
    search: Request<Vec<ArtworkGame>>,
    pub match_limit: usize,
    pub remote: Option<ArtworkGame>,
    results: Request<ArtworkPage>,
    pub page: u32,
    pub saved_page: usize,
}

impl ArtworkBrowser {
    pub fn candidates(&self) -> &[ArtworkCandidate] {
        match &self.results {
            Request::Received(page) => &page.images,
            _ => &[],
        }
    }

    pub fn receive_games(&mut self, job: JobId, games: Vec<ArtworkGame>) {
        self.search.receive(job, games);
    }

    pub fn receive_page(
        &mut self,
        job: JobId,
        kind: ArtworkKind,
        page: u32,
        images: Vec<ArtworkCandidate>,
        has_more: bool,
    ) {
        if self.kind == kind && self.page == page {
            self.results.receive(job, ArtworkPage { images, has_more });
        }
    }
}

impl Default for ArtworkBrowser {
    fn default() -> Self {
        Self {
            kind: ArtworkKind::Cover,
            online: false,
            identifying: false,
            query: TextEdit::new(""),
            search: Request::Empty,
            match_limit: 24,
            remote: None,
            results: Request::Empty,
            page: 1,
            saved_page: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_requested_artwork_page_can_enable_next_page() {
        let mut browser = ArtworkBrowser {
            results: Request::submitted(Some(2)),
            ..ArtworkBrowser::default()
        };
        for (job, kind, page) in [
            (1, ArtworkKind::Cover, 1),
            (2, ArtworkKind::Logo, 1),
            (2, ArtworkKind::Cover, 2),
        ] {
            browser.receive_page(job, kind, page, Vec::new(), true);
            assert_eq!(browser.results.pending_job(), Some(2));
        }
        browser.receive_page(2, ArtworkKind::Cover, 1, Vec::new(), true);
        browser.receive_page(2, ArtworkKind::Cover, 1, Vec::new(), false);
        assert!(matches!(browser.results, Request::Received(page) if page.has_more));
    }
}

impl State {
    pub fn search_artwork_games(&mut self) {
        let Some(game_id) = self.editor.game_id.clone() else {
            return;
        };
        let query = self.editor.artwork.query.text.trim().to_owned();
        if query.is_empty() {
            self.error = Some("Enter a game name, SteamGridDB URL or #ID.".into());
            return;
        }
        self.editor.artwork.match_limit = 24;
        self.editor.artwork.search = Request::submitted(self.submit(Command::SearchArtworkGames {
            provider_id: "steamgriddb".into(),
            game_id,
            query,
        }));
    }

    pub fn load_artwork_page(&mut self, page: u32) {
        let Some(game_id) = self.editor.game_id.clone() else {
            return;
        };
        let remote_game_id = self
            .editor
            .artwork
            .remote
            .as_ref()
            .map(|game| game.id.clone());
        self.editor.artwork.page = page.max(1);
        self.editor.artwork.results = Request::submitted(self.submit(Command::ListArtwork {
            provider_id: "steamgriddb".into(),
            game_id,
            remote_game_id,
            kind: self.editor.artwork.kind,
            page: self.editor.artwork.page,
        }));
    }

    pub fn set_artwork_kind(&mut self, kind: ArtworkKind) {
        self.editor.artwork.kind = kind;
        self.editor.artwork.saved_page = 0;
        self.editor.artwork.results = Request::Empty;
        self.editor.artwork.page = 1;
        if self.editor.artwork.online {
            self.load_artwork_page(1);
        }
    }
}

pub fn view(state: &State, kit: &Kit, _: &mut Vec<El>) -> El {
    let browser = &state.editor.artwork;
    let kinds = [
        ArtworkKind::Cover,
        ArtworkKind::Background,
        ArtworkKind::Logo,
        ArtworkKind::Icon,
    ];
    let index = kinds
        .iter()
        .position(|kind| kind == &browser.kind)
        .unwrap_or(0);
    let tabs = SegmentedControl::new(&["Cover", "Background", "Logo", "Icon"], Some(index))
        .width(None)
        .on_pick(move |s: &mut State, index, _| {
            if let Some(kind) = kinds.get(index) {
                s.set_artwork_kind(*kind);
            }
        })
        .build(kit)
        .key("artwork-kinds");
    let mut body = col().w_full().gap(14.0).child(tabs).child(
        row()
            .gap(8.0)
            .child(
                button("Your images")
                    .on_press(|s: &mut State| {
                        s.editor.artwork.online = false;
                        s.editor.artwork.identifying = false;
                    })
                    .build(kit),
            )
            .child(
                button("Upload…")
                    .on_press_tx(|s: &mut State, tx| {
                        let game_id = s.editor.game_id.clone();
                        let kind = s.editor.artwork.kind;
                        tx.open_file(
                            FileDialogOptions::default()
                                .filter("Artwork", &["png", "jpg", "jpeg", "webp"]),
                            move |s: &mut State, result, _| match result {
                                Ok(Some(path)) if s.editor.game_id == game_id => {
                                    if let Some(game_id) = game_id {
                                        s.submit(Command::ImportArtwork {
                                            game_id,
                                            kind,
                                            path,
                                        });
                                    }
                                }
                                Err(error) => s.error = Some(error.to_string()),
                                _ => {}
                            },
                        );
                    })
                    .build(kit)
                    .key("upload-artwork"),
            )
            .child(
                button("Find more artwork")
                    .disabled(state.headless)
                    .on_press(|s: &mut State| {
                        s.editor.artwork.online = true;
                        s.editor.artwork.identifying = false;
                        s.load_artwork_page(1);
                    })
                    .build(kit),
            )
            .child(
                button("Re-identify…")
                    .disabled(state.headless)
                    .on_press(|s: &mut State| s.editor.artwork.identifying = true)
                    .build(kit),
            ),
    );
    if browser.online || browser.identifying {
        body = body.child(search(state, kit));
        if !browser.identifying {
            body = body.child(pagination(state, kit));
            let mut images = row().w_full().flex_wrap().gap(12.0);
            let candidates = browser.candidates();
            for candidate in candidates {
                let candidate = candidate.clone();
                let thumbnail = candidate
                    .preview_path
                    .as_ref()
                    .map(|path| crate::library::image(state, path, kit))
                    .unwrap_or_else(|| el().fill(kit.c.layer_02));
                let title = format!(
                    "{} · {}×{}",
                    candidate.author, candidate.width, candidate.height
                );
                images = images.child(
                    col()
                        .key(format!("online-artwork-{}", candidate.id))
                        .w(150.0)
                        .gap(6.0)
                        .child(thumbnail.w_full().h(115.0).radius(kit.radius.md))
                        .child(hint(title, kit))
                        .child(
                            button("Use image")
                                .disabled(state.busy())
                                .on_press(move |s: &mut State| {
                                    if let Some(game_id) = s.editor.game_id.clone() {
                                        s.submit(Command::SelectArtwork {
                                            game_id,
                                            candidate: candidate.clone(),
                                        });
                                    }
                                })
                                .build(kit),
                        ),
                );
            }
            if candidates.is_empty() {
                images = images.child(hint(
                    if state.job_active(browser.results.pending_job()) {
                        "Loading artwork…"
                    } else {
                        "No images on this page."
                    },
                    kit,
                ));
            }
            body = body.child(images).child(pagination(state, kit));
        }
    } else {
        let mut images = row().w_full().flex_wrap().gap(12.0);
        let saved = saved_assets(state);
        if let Some(game) = state.editor.game_id.as_ref().and_then(|id| state.game(id)) {
            for asset in saved.iter().skip(browser.saved_page * 24).take(24) {
                let selected = game
                    .artwork
                    .get(&browser.kind)
                    .is_some_and(|current| current.id == asset.id);
                let asset_id = asset.id.clone();
                let path = if state.images.contains_key(&asset.thumbnail_path) {
                    &asset.thumbnail_path
                } else {
                    &asset.image_path
                };
                images = images.child(
                    col()
                        .key(format!("saved-artwork-{}", asset.id))
                        .w(150.0)
                        .gap(6.0)
                        .child(
                            crate::library::image(state, path, kit)
                                .w_full()
                                .h(120.0)
                                .radius(kit.radius.md),
                        )
                        .child(
                            button(if selected { "✓ Current" } else { "Use image" })
                                .on_press(move |s: &mut State| {
                                    if let Some(game_id) = s.editor.game_id.clone() {
                                        s.submit(Command::SelectLocalArtwork {
                                            game_id,
                                            asset_id: asset_id.clone(),
                                        });
                                    }
                                })
                                .build(kit),
                        ),
                );
            }
        }
        if saved.is_empty() {
            images = images.child(hint(
                "No saved images. Upload an image or find artwork online.",
                kit,
            ));
        }
        body = body.child(images);
        if saved.len() > 24 {
            let last = saved.len().saturating_sub(1) / 24;
            body = body.child(
                row()
                    .gap(10.0)
                    .child(
                        button("Previous saved images")
                            .disabled(browser.saved_page == 0)
                            .on_press(|s: &mut State| {
                                s.editor.artwork.saved_page =
                                    s.editor.artwork.saved_page.saturating_sub(1)
                            })
                            .build(kit),
                    )
                    .child(
                        button("Next saved images")
                            .disabled(browser.saved_page >= last)
                            .on_press(move |s: &mut State| {
                                s.editor.artwork.saved_page =
                                    (s.editor.artwork.saved_page + 1).min(last)
                            })
                            .build(kit),
                    ),
            );
        }
    }
    body.on_drop_files(|s: &mut State, paths, _| {
        if let (Some(game_id), Some(path)) = (s.editor.game_id.clone(), paths.first()) {
            s.submit(Command::ImportArtwork {
                game_id,
                kind: s.editor.artwork.kind,
                path: path.clone(),
            });
        }
    })
}

pub fn saved_assets(state: &State) -> Vec<&ArtworkAsset> {
    let mut seen = std::collections::BTreeSet::new();
    state
        .editor
        .game_id
        .as_ref()
        .and_then(|id| state.game(id))
        .map(|game| {
            game.artwork
                .values()
                .chain(game.artwork_history.iter())
                .filter(|asset| asset.kind == state.editor.artwork.kind)
                .filter(|asset| seen.insert(&asset.id))
                .collect()
        })
        .unwrap_or_default()
}

fn search(state: &State, kit: &Kit) -> El {
    let browser = &state.editor.artwork;
    let mut results = col()
        .w_full()
        .gap(8.0)
        .child(field(
            "Game name, SteamGridDB URL or #ID",
            "artwork-search",
            &browser.query,
            |s| &mut s.editor.artwork.query,
            kit,
        ))
        .child(
            primary("Search games")
                .disabled(state.headless || state.job_active(browser.search.pending_job()))
                .on_press(|s: &mut State| s.search_artwork_games())
                .build(kit)
                .key("search-artwork-games"),
        );
    if let Some(remote) = &browser.remote {
        let remote_id = remote.id.clone();
        results = results
            .child(hint(format!("Browsing artwork for {}", remote.name), kit))
            .child(
                button("Save artwork match")
                    .on_press(move |s: &mut State| {
                        if let Some(game_id) = s.editor.game_id.clone() {
                            s.submit(Command::SetArtworkGame {
                                provider_id: "steamgriddb".into(),
                                game_id,
                                remote_game_id: remote_id.clone(),
                            });
                        }
                    })
                    .build(kit),
            );
    }
    let Request::Received(matches) = &browser.search else {
        return results;
    };
    for matched in matches.iter().take(browser.match_limit) {
        let matched = matched.clone();
        results = results.child(button(&matched.name).on_press(move |s: &mut State| {
            if s.editor.artwork.identifying {
                if let Some(game_id) = s.editor.game_id.clone() {
                    s.confirm("Change game identity?", "Automatic metadata will be refreshed for this identity. Manual edits are retained.", Command::ReidentifyGame { game_id, matched: matched.clone() });
                }
            } else {
                s.editor.artwork.remote = Some(matched.clone());
                s.editor.artwork.search = Request::Empty;
                s.load_artwork_page(1);
            }
        }).build(kit));
    }
    if matches.len() > browser.match_limit {
        results = results.child(
            button("Load more games")
                .on_press(|s: &mut State| s.editor.artwork.match_limit += 24)
                .build(kit),
        );
    }
    results
}

fn pagination(state: &State, kit: &Kit) -> El {
    let browser = &state.editor.artwork;
    let loading = state.job_active(browser.results.pending_job());
    let has_more = matches!(&browser.results, Request::Received(page) if page.has_more);
    row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            button("Previous page")
                .disabled(browser.page <= 1 || loading)
                .on_press(|s: &mut State| {
                    s.load_artwork_page(s.editor.artwork.page.saturating_sub(1))
                })
                .build(kit),
        )
        .child(label(format!("Page {}", browser.page), 12.0, 400.0, kit))
        .child(
            button("Next page")
                .disabled(!has_more || loading)
                .on_press(|s: &mut State| s.load_artwork_page(s.editor.artwork.page + 1))
                .build(kit),
        )
}

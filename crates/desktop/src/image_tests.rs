//! Isolated artwork fixtures: no personal library, credentials, or network providers.
use super::*;
use std::collections::BTreeSet;

fn fixture(count: usize) -> State {
    let mut state = State::for_test();
    let template = state.snapshot.games[0].clone();
    let directory = state.snapshot.paths.cache_directory.join("image-tests");
    std::fs::create_dir_all(&directory).unwrap();
    state.snapshot.games = (0..count)
        .map(|index| {
            let mut game = template.clone();
            game.id = GameId(format!("image-test-{index:04}"));
            game.discovered_title = format!("Game {index:04}");
            game.metadata.title = None;
            game.catalogue_metadata.title = None;
            game.last_launched = Some(index as u64);
            game.artwork = [
                ArtworkKind::Cover,
                ArtworkKind::Background,
                ArtworkKind::Logo,
            ]
            .into_iter()
            .map(|kind| {
                (
                    kind,
                    ArtworkAsset {
                        id: format!("{index}-{kind:?}"),
                        kind,
                        image_path: directory.join(format!("{index}-{kind:?}-full.png")),
                        thumbnail_path: directory.join(format!("{index}-{kind:?}-thumb.png")),
                        provider_id: "fixture".into(),
                        source_url: None,
                        author: "Fixture".into(),
                    },
                )
            })
            .collect();
            game
        })
        .collect::<Vec<_>>()
        .into();
    state.selected = None;
    state.image_cache = Some(ImageCache::new(Arc::new(|| {})));
    state
}

fn write_images(state: &State) {
    let pixels = image::RgbaImage::from_pixel(2, 3, image::Rgba([40, 90, 180, 255]));
    for game in state.snapshot.games.iter() {
        for asset in game.artwork.values() {
            pixels.save(&asset.image_path).unwrap();
            pixels.save(&asset.thumbnail_path).unwrap();
        }
    }
}

fn pixel_identity(state: &State, path: &PathBuf) -> usize {
    let image = state.images.get(path).expect("retained image handle");
    assert!(image.is_ready());
    assert!(image.error().is_none(), "{:?}", image.error());
    image.pixels() as *const rune::Pixels as usize
}

#[test]
fn library_thumbnails_survive_repeated_recents_navigation_without_redecoding() {
    for layout in [
        LibraryLayout::Covers,
        LibraryLayout::Pills,
        LibraryLayout::Tiles,
    ] {
        let mut state = fixture(40);
        write_images(&state);
        state.appearance.library_layout = layout;
        state.navigate(Screen::Library);
        let kind = if layout == LibraryLayout::Tiles {
            ArtworkKind::Background
        } else {
            ArtworkKind::Cover
        };
        let thumbnails: Vec<_> = state
            .visible_games()
            .into_iter()
            .take(PAGE_SIZE)
            .map(|game| game.artwork[&kind].thumbnail_path.clone())
            .collect();
        let identities: Vec<_> = thumbnails
            .iter()
            .map(|path| pixel_identity(&state, path))
            .collect();
        // A second decode would now fail, rather than being masked by a fast disk/worker.
        for path in &thumbnails {
            std::fs::remove_file(path).unwrap();
        }
        state.headless = false;
        for _ in 0..3 {
            state.navigate(Screen::Recents);
            for (path, identity) in thumbnails.iter().zip(&identities) {
                assert_eq!(pixel_identity(&state, path), *identity);
            }
            state.navigate(Screen::Library);
            for (path, identity) in thumbnails.iter().zip(&identities) {
                assert_eq!(pixel_identity(&state, path), *identity);
            }
        }
    }
}

#[test]
fn recents_and_wall_thumbnails_stay_ready_while_library_is_open() {
    for layout in [RecentsLayout::Carousel, RecentsLayout::InfiniteWall] {
        let mut state = fixture(240);
        write_images(&state);
        state.appearance.recents_layout = layout;
        state.wall_start.store(100, Ordering::Relaxed);
        state.navigate(Screen::Recents);
        let paths: BTreeSet<_> = state.navigation_thumbnails().into_iter().collect();
        let thumbnails: Vec<_> = state
            .games_for_screen(Screen::Recents)
            .into_iter()
            .take(PAGE_SIZE)
            .flat_map(|game| {
                game.artwork
                    .values()
                    .map(|asset| asset.thumbnail_path.clone())
            })
            .filter(|path| paths.contains(path))
            .collect();
        let identities: Vec<_> = thumbnails
            .iter()
            .map(|path| pixel_identity(&state, path))
            .collect();
        for path in &thumbnails {
            std::fs::remove_file(path).unwrap();
        }
        state.headless = false;
        state.navigate(Screen::Library);
        for (path, identity) in thumbnails.iter().zip(&identities) {
            assert_eq!(pixel_identity(&state, path), *identity);
        }
        state.navigate(Screen::Recents);
        for (path, identity) in thumbnails.iter().zip(&identities) {
            assert_eq!(pixel_identity(&state, path), *identity);
        }
        if layout == RecentsLayout::InfiniteWall {
            let wall_game = state.games_for_screen(Screen::Recents)[100];
            assert!(
                state
                    .images
                    .contains_key(&wall_game.artwork[&ArtworkKind::Cover].thumbnail_path)
            );
        }
    }
}

#[test]
fn first_library_visit_and_history_navigation_use_prewarmed_pixels() {
    let mut state = fixture(80);
    write_images(&state);
    state.navigate(Screen::Recents);
    let path = state.snapshot.games[10].artwork[&ArtworkKind::Cover]
        .thumbnail_path
        .clone();
    let identity = pixel_identity(&state, &path);
    assert!(
        !state
            .images
            .contains_key(&state.snapshot.games[50].artwork[&ArtworkKind::Cover].thumbnail_path)
    );
    std::fs::remove_file(&path).unwrap();
    state.headless = false;
    let mut rt = rune::Runtime::new(
        state,
        |_, _| rune::el(),
        (1280.0, 840.0),
        rune::Env::new(true, 1.0),
    );
    rt.update(|state, tx| {
        tx.instant();
        state.navigate(Screen::Library);
    });
    assert_eq!(pixel_identity(&rt.state, &path), identity);
    rt.update(|state, tx| state.go_back(tx));
    assert!(rt.state.screen == Screen::Recents);
    assert_eq!(pixel_identity(&rt.state, &path), identity);
    rt.update(|state, tx| state.go_forward(tx));
    assert!(rt.state.screen == Screen::Library);
    assert_eq!(pixel_identity(&rt.state, &path), identity);
}

#[test]
fn navigation_retention_is_bounded_and_releases_old_scroll_windows() {
    let mut state = fixture(400);
    state.navigate(Screen::Recents);
    for start in [60, 120, 180, 240, 300] {
        state.library_start.store(start, Ordering::Relaxed);
        state.update_images();
        let current = &state.snapshot.games[start].artwork[&ArtworkKind::Cover].thumbnail_path;
        assert!(state.images.contains_key(current));
        assert!(
            state
                .images
                .contains_key(&state.snapshot.games[0].artwork[&ArtworkKind::Cover].thumbnail_path)
        );
        assert!(
            state.images.len() <= PAGE_SIZE * 4,
            "retained {} handles",
            state.images.len()
        );
        if start > 60 {
            assert!(!state.images.contains_key(
                &state.snapshot.games[start - 60].artwork[&ArtworkKind::Cover].thumbnail_path
            ));
        }
        // Only the active Recents selection/nearby games get full-resolution assets.
        assert!(
            !state
                .images
                .contains_key(&state.snapshot.games[start].artwork[&ArtworkKind::Cover].image_path)
        );
    }
    state.navigate(Screen::Settings);
    assert!(
        !state
            .images
            .contains_key(&state.snapshot.games[300].artwork[&ArtworkKind::Cover].thumbnail_path)
    );
}

#[test]
fn prewarming_respects_library_filters_sorting_and_tile_cover_fallback() {
    let mut state = fixture(80);
    state.appearance.library_layout = LibraryLayout::Tiles;
    state.filter = LibraryFilter::Favourites;
    state.sort_reverse = true;
    for game in Arc::make_mut(&mut state.snapshot.games) {
        game.favourite = game.id.0.ends_with('0');
        game.artwork.remove(&ArtworkKind::Background);
    }
    state.navigate(Screen::Recents);
    let library = state.games_for_screen(Screen::Library);
    assert_eq!(library.len(), 8);
    assert_eq!(library[0].id.0, "image-test-0070");
    let paths: BTreeSet<_> = state.navigation_thumbnails().into_iter().collect();
    for game in library {
        assert!(paths.contains(&game.artwork[&ArtworkKind::Cover].thumbnail_path));
    }
    assert!(!paths.contains(&state.snapshot.games[10].artwork[&ArtworkKind::Logo].thumbnail_path));
    state.appearance.library_layout = LibraryLayout::Compact;
    assert!(
        !state
            .navigation_thumbnails()
            .contains(&state.snapshot.games[10].artwork[&ArtworkKind::Cover].thumbnail_path)
    );
}

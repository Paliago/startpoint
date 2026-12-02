use startpoint_core::SteamProvider;
use startpoint_sdk::{DiscoveryProvider, DiscoverySettings, JobContext};
use std::{fs, path::Path, time::Instant};

const GAMES: u32 = 128;

fn populate(root: &Path) {
    fs::create_dir(root).unwrap();
    let apps = root.join("steamapps");
    fs::create_dir_all(apps.join("common/Game")).unwrap();
    let escaped = root.to_str().unwrap().replace('\\', "\\\\");
    fs::write(
        apps.join("libraryfolders.vdf"),
        format!(r#""libraryfolders" {{ "0" {{ "path" "{escaped}" }} }}"#),
    )
    .unwrap();
    for id in 1..=GAMES {
        fs::write(
            apps.join(format!("appmanifest_{id}.acf")),
            format!(r#""AppState" {{ "appid" "{id}" "name" "Game {id}" "installdir" "Game" "StateFlags" "4" }}"#),
        )
        .unwrap();
        let cache = root.join("appcache/librarycache").join(id.to_string());
        fs::create_dir_all(&cache).unwrap();
        for index in 0..16 {
            fs::write(cache.join(format!("{index:02}-landscape.jpg")), []).unwrap();
        }
        fs::write(cache.join("portrait-library_600x900.jpg"), []).unwrap();
    }
}

fn main() {
    let root = std::env::current_dir().unwrap().join("steam-probe-library");
    if std::env::args().nth(1).as_deref() == Some("prepare") {
        populate(&root);
        return;
    }
    let settings = DiscoverySettings {
        steam_directory: Some(root),
        ..Default::default()
    };
    let context = JobContext::new(Default::default(), |_| {});
    let start = Instant::now();
    let report = SteamProvider.discover(&settings, &context).unwrap();
    let elapsed = start.elapsed();
    assert!(report.complete, "{:?}", report.warnings);
    assert_eq!(report.games.len(), GAMES as usize);
    assert!(report.games.iter().all(|game| game.local_cover.as_ref()
        .and_then(|path| path.file_name())
        .is_some_and(|name| name == "portrait-library_600x900.jpg")));
    println!("strobe:metric discovery_us={}", elapsed.as_micros());
}

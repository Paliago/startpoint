use crate::{
    components::*,
    icons,
    state::{Overlay, Screen, State},
};
use rune::{Color, Cx, El, el, row};
use rune_kit::{ButtonVariant, Kit};

pub const HEIGHT: f32 = 36.0;
pub const TOP: f32 = 10.0;
pub const SIDE: f32 = 12.0;
pub const INSET: f32 = 4.0;
pub const GAP: f32 = 2.0;

pub fn surface(state: &State, kit: &Kit) -> El {
    let mut surface = row()
        .center_y()
        .padding(INSET)
        .gap(GAP)
        .radius(12.0)
        .continuous_corners()
        .fill(kit.c.page.alpha(if state.appearance.window_translucency {
            0.82
        } else {
            1.0
        }))
        .border(0.5, kit.c.text_base.alpha(0.12))
        .shadow(3.0, 12.0, Color::BLACK.alpha(0.09));
    if state.appearance.window_translucency {
        surface = surface.backdrop_blur(16.0);
    }
    surface
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit, width: f32, layers: &mut Vec<El>) -> El {
    let reserve = (cx.titlebar_inset() - 10.0).max(0.0);
    let mut controls = surface(state, kit)
        .key("window-toolbar")
        .role("toolbar")
        .label("Window and navigation controls")
        .window_drag();
    if reserve > 0.0 {
        controls = controls.child(el().key("native-window-controls").w(reserve).h(28.0));
    }
    if cfg!(any(target_os = "windows", target_os = "linux")) {
        let mut menu = rune_kit::Menu::new("application-menu");
        for (name, screen, mnemonic) in [
            ("Recents", Screen::Recents, 'r'),
            ("Library", Screen::Library, 'l'),
            ("Activity", Screen::Activity, 'a'),
            ("Settings", Screen::Settings, 's'),
        ] {
            menu = menu.item(
                rune_kit::MenuItem::new(name)
                    .access_key(mnemonic)
                    .on_select(move |s: &mut State| {
                        s.open_select = None;
                        s.navigate(screen);
                    }),
            );
        }
        let bar = rune_kit::Menubar::new("application-menubar")
            .label("Application menu")
            .menu(rune_kit::MenubarMenu::new("Menu", menu).access_key('m'))
            .open(state.open_select.as_deref())
            .on_open_change(|s: &mut State, key| s.open_select = key.map(str::to_owned))
            .build(kit, layers);
        controls = controls.child(bar);
    }
    controls = controls
        .child(
            toolbar_icon(&icons::SIDEBAR, "Toggle sidebar", kit)
                .size(28.0, 28.0)
                .disabled(state.screen == Screen::ComponentEffects)
                .on_press_tx(|s: &mut State, tx| {
                    crate::motion::fold(tx);
                    s.appearance.sidebar_visible = !s.appearance.sidebar_visible;
                    s.save_appearance();
                })
                .key("sidebar-toggle"),
        )
        .child(
            toolbar_icon(&icons::BACK, "Back", kit)
                .size(28.0, 28.0)
                .disabled(!state.can_go_back())
                .opacity(if state.can_go_back() { 1.0 } else { 0.3 })
                .on_press_tx(|s: &mut State, tx| s.go_back(tx))
                .key("navigate-back"),
        )
        .child(
            toolbar_icon(&icons::FORWARD, "Forward", kit)
                .size(28.0, 28.0)
                .disabled(!state.can_go_forward())
                .opacity(if state.can_go_forward() { 1.0 } else { 0.3 })
                .on_press_tx(|s: &mut State, tx| s.go_forward(tx))
                .key("navigate-forward"),
        )
        .child(if state.overlay == Overlay::Commands {
            el().w(28.0).h(28.0)
        } else {
            toolbar_icon(kit.glyph.search, "Search or run a command", kit)
                .size(28.0, 28.0)
                .on_press_tx(|s: &mut State, tx| {
                    tx.animated();
                    s.open_commands(String::new(), true);
                })
                .key("search")
                .matched("command-surface")
                .motion(rune::Spring::new(0.24, 0.0))
        })
        .child(
            toolbar_icon(&icons::SETTINGS, "Settings", kit)
                .size(28.0, 28.0)
                .on_press_tx(|s: &mut State, tx| {
                    tx.instant();
                    s.navigate(Screen::Settings);
                })
                .key("settings"),
        );
    let mut navigation = row().w_full().gap(2.0).role("tablist").focus_group();
    for (key, title, screen) in [
        ("recents", "Recents", Screen::Recents),
        ("library", "Library", Screen::Library),
        ("activity", "Activity", Screen::Activity),
    ] {
        let selected = state.screen == screen;
        navigation = navigation.child(
            button(title)
                .variant(ButtonVariant::Ghost)
                .on_press_tx(move |s: &mut State, tx| {
                    tx.instant();
                    s.navigate(screen);
                })
                .build(kit)
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .px(10.0)
                .fill(if selected {
                    kit.c.text_base.alpha(0.08)
                } else {
                    Color::TRANSPARENT
                })
                .key(key)
                .role("tab")
                .focus_selected(selected),
        );
    }
    let navigation_width = if width < 1000.0 { 222.0 } else { 246.0 };
    let navigation = surface(state, kit)
        .key("screen-toolbar")
        .w(navigation_width)
        .window_drag()
        .child(navigation);
    let notifications = toolbar_icon(&icons::NOTIFICATIONS, "Activity & Notifications", kit)
        .size(28.0, 28.0)
        .on_press(|s: &mut State| s.show_overlay(Overlay::Notifications))
        .key("notifications");
    #[cfg(feature = "self-update")]
    let notifications = if let Some(status) = state.updater.notification_status() {
        notifications.description(status).child(
            el().size(5.0, 5.0)
                .radius(2.5)
                .pin(None, Some(3.0), Some(3.0), None)
                .fill(kit.c.text_accent)
                .inert()
                .a11y_hidden(),
        )
    } else {
        notifications
    };
    #[allow(unused_mut)]
    let mut actions = surface(state, kit)
        .key("action-toolbar")
        .role("toolbar")
        .label("Application actions")
        .window_drag()
        .child(
            toolbar_icon(&icons::CUSTOMIZE, "Customize", kit)
                .size(28.0, 28.0)
                .on_press(|s: &mut State| s.show_overlay(Overlay::Customize))
                .key("customize"),
        )
        .child(
            toolbar_icon(&icons::REFRESH, "Refresh installed games", kit)
                .size(28.0, 28.0)
                .on_press(|s: &mut State| {
                    s.submit(startpoint_sdk::Command::RefreshLibrary);
                })
                .key("refresh-library"),
        )
        .child(
            toolbar_icon(&icons::ADD, "Add a game", kit)
                .size(28.0, 28.0)
                .on_press(|s: &mut State| {
                    s.manual = crate::editor::ManualDraft::default();
                    s.show_overlay(Overlay::AddGame);
                })
                .key("add-game"),
        )
        .child(notifications);
    #[cfg(target_os = "windows")]
    {
        actions = actions
            .child(el().w(1.0).h(14.0).fill(kit.c.text_base.alpha(0.1)))
            .child(crate::window_chrome::controls(state, kit));
    }
    row()
        .key("toolbar")
        .w(width - 2.0 * SIDE)
        .h(HEIGHT)
        .gap(12.0)
        .center_y()
        .window_drag()
        .child(controls)
        .child(navigation)
        .child(
            el().key("titlebar-drag")
                .grow(1.0)
                .min_w(24.0)
                .h_full()
                .window_drag(),
        )
        .child(actions)
}

#[cfg(test)]
#[path = "toolbar_tests.rs"]
mod tests;

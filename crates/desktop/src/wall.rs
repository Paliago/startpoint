use crate::{
    components::*,
    library,
    state::{Overlay, State},
};
use rune::{El, GrowthSpec, ScrollSpec, col, el, row};
use rune_kit::Kit;
use startpoint_sdk::ArtworkKind;
use std::sync::atomic::Ordering;

pub fn view(state: &State, kit: &Kit, width: f32) -> El {
    let available = width
        - if state.sidebar_open() {
            state.appearance.sidebar_width.clamp(176.0, 400.0) + 24.0
        } else {
            0.0
        };
    let mut columns = 2;
    let mut column_count = 2.0;
    while (column_count + 1.0) * 170.0 <= available - 10.0 {
        columns += 1;
        column_count += 1.0;
    }
    let cover_width = ((available - 10.0 * (column_count + 1.0)) / column_count).max(1.0);
    let height = cover_width * 1.5;
    let palette = kit.clone();
    let order: std::sync::Arc<Vec<_>> = std::sync::Arc::new(
        state
            .visible_games()
            .iter()
            .map(|game| game.id.clone())
            .collect(),
    );
    let keys = order.clone();
    col()
        .key("infinite-wall")
        .w_full()
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .key("wall-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .gap(10.0)
                .px(10.0)
                .virtual_grid(
                    order.len(),
                    (cover_width, height),
                    move |_: &State, index| format!("wall-tile-{}", keys[index].0).into(),
                    move |state: &State, index| {
                        let Some(game) = state.game(&order[index]) else {
                            return el();
                        };
                        let selected = game.id.clone();
                        let launch = game.id.clone();
                        let hover_id = game.id.clone();
                        let hovered = state.wall_hover.as_ref() == Some(&game.id);
                        let emphasized = hovered && !state.reduced_motion;
                        let mut cover = el()
                            .key(format!("wall-tile-{}", game.id.0))
                            .size(cover_width, height)
                            .radius(6.0)
                            .clip_rounded(6.0)
                            .hover_group()
                            .offset(0.0, if emphasized { -6.0 } else { 0.0 })
                            .scale(if emphasized { 1.06 } else { 1.0 })
                            .scale_motion(crate::motion::wall_hover())
                            .offset_motion(crate::motion::wall_hover())
                            .hover_delays(
                                if state.wall_hover.is_some() {
                                    std::time::Duration::ZERO
                                } else {
                                    std::time::Duration::from_millis(180)
                                },
                                std::time::Duration::ZERO,
                            )
                            .on_hover_change(move |state: &mut State, inside, tx| {
                                tx.animated();
                                if inside {
                                    state.wall_hover = Some(hover_id.clone());
                                } else if state.wall_hover.as_ref() == Some(&hover_id) {
                                    state.wall_hover = None;
                                }
                            })
                            .cursor(rune::Cursor::Pointer)
                            .hover(palette.c.hover)
                            .child(
                                if state.overlay == Overlay::WallFocus
                                    && state.wall_focus.as_ref() == Some(&game.id)
                                {
                                    el().w_full().h_full().fill(palette.c.layer_02)
                                } else {
                                    library::artwork(
                                        state,
                                        game,
                                        ArtworkKind::Cover,
                                        false,
                                        &palette,
                                    )
                                    .w_full()
                                    .h_full()
                                    .matched(format!("wall-artwork-{}", game.id.0))
                                    .inert()
                                },
                            )
                            .child(
                                el().key(format!("wall-cover-{}", game.id.0))
                                    .absolute(0.0, if index < columns { 64.0 } else { 0.0 })
                                    .w_full()
                                    .h(height - if index < columns { 64.0 } else { 0.0 })
                                    .role("button")
                                    .label(game.title())
                                    .focusable(true)
                                    .on_press(move |state: &mut State| {
                                        state.select(selected.clone());
                                        state.wall_focus = Some(selected.clone());
                                        state.show_overlay(Overlay::WallFocus);
                                    }),
                            )
                            .child(
                                el().absolute(0.0, 0.0)
                                    .w_full()
                                    .h_full()
                                    .fill(rune::Color::BLACK)
                                    .opacity(if state.wall_hover.is_some() && !hovered {
                                        0.2
                                    } else {
                                        0.0
                                    })
                                    .opacity_motion(crate::motion::wall_hover())
                                    .inert(),
                            )
                            .child(
                                button("Play")
                                    .on_press(move |state: &mut State| state.launch(launch.clone()))
                                    .build(&palette)
                                    .absolute((cover_width - 70.0) * 0.5, height - 44.0)
                                    .w(70.0)
                                    .h(28.0)
                                    .radius(14.0)
                                    .opacity(if hovered { 1.0 } else { 0.0 })
                                    .opacity_motion(crate::motion::wall_hover())
                                    .disabled(!hovered)
                                    .key(format!("wall-play-{}", game.id.0)),
                            );
                        if hovered {
                            cover = cover.raise();
                        }
                        cover
                    },
                )
                .virtual_grid_cols(columns)
                .on_visible_rows(|s: &mut State, visible| {
                    s.wall_start.store(visible.start, Ordering::Relaxed);
                    false
                }),
        )
}

fn focus(state: &State, kit: &Kit, height: f32) -> El {
    let game = state
        .wall_focus
        .as_ref()
        .and_then(|id| state.snapshot.games.iter().find(|game| &game.id == id));
    if let Some(game) = game {
        let launch = game.id.clone();
        col()
            .gap(16.0)
            .center()
            .child(
                library::artwork(state, game, ArtworkKind::Cover, true, kit)
                    .size(height * 2.0 / 3.0, height)
                    .matched(format!("wall-artwork-{}", game.id.0))
                    .clip_rounded(10.0),
            )
            .child(heading(game.title(), 2, 24.0, kit).wrap())
            .child(
                primary("Play")
                    .on_press(move |state: &mut State| state.launch(launch.clone()))
                    .build(kit),
            )
    } else {
        hint("Artwork is unavailable.", kit)
    }
}

pub fn overlay(state: &State, kit: &Kit, size: [f32; 2], layers: &mut Vec<El>) {
    let height = (size[1] - 240.0).clamp(240.0, 620.0);
    layers.push(
        el().key("wall-focus-scrim")
            .absolute(0.0, 64.0)
            .w_full()
            .h(size[1] - 64.0)
            .fill(rune::Color::BLACK.alpha(0.8))
            .a11y_hidden(),
    );
    let panel = col()
        .key("wall-focus-dialog")
        .role("dialog")
        .label("Expanded artwork")
        .w(height * 2.0 / 3.0 + 32.0)
        .gap(8.0)
        .child(
            row().w_full().justify_end().child(
                toolbar_icon(kit.glyph.close, "Close artwork", kit)
                    .on_press(|s: &mut State| s.close_overlay()),
            ),
        )
        .child(focus(state, kit, height))
        .modal(true, |s: &mut State| s.close_overlay())
        .modal_click_outside(true);
    layers.push(
        el().key("wall-focus-layer")
            .absolute(0.0, 64.0)
            .w_full()
            .h(size[1] - 64.0)
            .clip_rounded(0.0)
            .center()
            .child(panel),
    );
}

//! Project planning & board widgets:
//! - [`Kanban`] (multi-column status board with tags, avatars, and pointer/keyboard column moves)

use std::f32::consts::PI;

use crate::a11y::{A11y, Role};
use crate::anim::Ease;
use crate::input::{CursorIcon, Key};
use crate::layout::{Align, Dir, Size, Style};
use crate::math::{vec2, Corners, Rect, Sides, Vec2};
use crate::theme::{Elevation, TextRole, Token};
use crate::ui::{LayerPlace, Sense, Ui};
use crate::Color;

use super::data::draw_chevron;
use super::toast::Tone;

#[derive(Default, Clone, Copy)]
struct KanbanDrag {
    card: Option<usize>,
    start: Vec2,
    grab: Vec2,
    width: f32,
    dragging: bool,
}

/// Column definition for [`Ui::kanban`].
#[derive(Clone, Debug)]
pub struct KanbanCol {
    pub title: String,
    pub tone: Tone,
}

impl KanbanCol {
    pub fn new(title: impl Into<String>, tone: Tone) -> Self {
        KanbanCol { title: title.into(), tone }
    }
}

/// Task card placed inside one column of [`Ui::kanban`].
#[derive(Clone, Debug)]
pub struct KanbanCard {
    pub id: String,
    pub col: usize,
    pub title: String,
    pub tag: Option<(String, Tone)>,
    pub assignee: Option<String>,
    pub meta: Option<String>,
}

impl KanbanCard {
    pub fn new(id: impl Into<String>, col: usize, title: impl Into<String>) -> Self {
        KanbanCard {
            id: id.into(),
            col,
            title: title.into(),
            tag: None,
            assignee: None,
            meta: None,
        }
    }
    pub fn tag(mut self, label: impl Into<String>, tone: Tone) -> Self {
        self.tag = Some((label.into(), tone));
        self
    }
    pub fn assignee(mut self, initials: impl Into<String>) -> Self {
        self.assignee = Some(initials.into());
        self
    }
    pub fn meta(mut self, text: impl Into<String>) -> Self {
        self.meta = Some(text.into());
        self
    }
}

fn col_dot_token(tone: Tone) -> Token {
    match tone {
        Tone::Neutral => Token::TextMuted,
        Tone::Accent => Token::Accent,
        Tone::Success => Token::Success,
        Tone::Warning => Token::Warning,
        Tone::Info => Token::Info,
        Tone::Danger => Token::Danger,
    }
}

impl Ui {
    /// Multi-column Kanban board. Cards can be moved across columns via the
    /// hover `<` / `>` triggers or `←` / `→` when focused. Returns
    /// `Some((card_index, new_col))` when a card moves.
    pub fn kanban(&mut self, key: impl std::hash::Hash, cols: &[KanbanCol], cards: &mut [KanbanCard]) -> Option<(usize, usize)> {
        let id = self.make_id(("kanban", key));
        let n_cols = cols.len().max(1);
        let mut moved: Option<(usize, usize)> = None;

        // Keyboard Left/Right move on any focused card.
        for (ci, card) in cards.iter_mut().enumerate() {
            let cid = id.with(("card", &card.id));
            if self.focused() == Some(cid) {
                if self.key_pressed_for(cid, Key::ArrowRight) && card.col + 1 < n_cols {
                    card.col += 1;
                    moved = Some((ci, card.col));
                } else if self.key_pressed_for(cid, Key::ArrowLeft) && card.col > 0 {
                    card.col -= 1;
                    moved = Some((ci, card.col));
                }
            }
        }

        // Pointer drag-and-drop state: resolves drop on release before laying out.
        let ptr = self.pointer();
        let down = self.pointer_down();
        let mut drag = *self.mem::<KanbanDrag>(id);
        let target_col = if drag.dragging {
            ptr.and_then(|p| {
                (0..cols.len()).find(|&ci| {
                    self.rect_of(id.with(("col", ci)))
                        .is_some_and(|r| p.x >= r.min.x - 6.0 && p.x <= r.max.x + 6.0)
                })
            })
        } else {
            None
        };
        if let Some(ci) = drag.card {
            if ci >= cards.len() {
                drag = KanbanDrag::default();
            } else if !down {
                if drag.dragging {
                    if let Some(tc) = target_col {
                        if cards[ci].col != tc {
                            cards[ci].col = tc;
                            moved = Some((ci, tc));
                        }
                    }
                }
                drag = KanbanDrag::default();
            } else if let Some(p) = ptr {
                if !drag.dragging && (p - drag.start).length() >= 4.0 {
                    drag.dragging = true;
                }
            }
        }
        *self.mem::<KanbanDrag>(id) = drag;

        let well_rad = self.look().card.radius;
        let card_rad = (well_rad - 2.0).max(6.0);

        // Columns never get narrower than a readable card: on narrow screens
        // the board scrolls sideways instead of breaking words.
        let col_min = self.look().control.text_size[1] * 13.0;
        let (_, sx) = self.scroll_row(("kanban_x", id), Style { width: Size::FILL, align: Align::Stretch, ..Default::default() }, |ui| {
            ui.kanban_board(id, cols, cards, n_cols, col_min, well_rad, card_rad, &mut moved, &mut drag, target_col)
        });
        *self.mem::<KanbanDrag>(id) = drag;

        // Floating dragged card preview above the board.
        if drag.dragging {
            if let (Some(ci), Some(p)) = (drag.card, ptr) {
                if let Some(card) = cards.get(ci) {
                    let at = p - drag.grab - vec2(0.0, 4.0);
                    let w = drag.width.max(160.0);
                    let c_bg = self.color(Token::SurfaceRaised);
                    let c_bd = self.color(Token::Accent);
                    let shadows = Elevation::Level3.shadows(self.theme.darkness(), self.color(Token::ShadowInk));
                    let fg_c = self.color(Token::Foreground);
                    let meta_c = self.color(Token::TextMuted);
                    let title = card.title.clone();
                    let tag = card.tag.clone();
                    let meta = card.meta.clone();
                    let assignee = card.assignee.clone();
                    self.layer(LayerPlace::Point(at), vec2(0.0, 0.0), 0.96, None, |ui| {
                        ui.begin(
                            Style { dir: Dir::Column, width: Size::Fixed(w), pad: Sides::all(11.0), gap: 8.0, ..Default::default() },
                            None,
                            Sense::NONE,
                            CursorIcon::Grabbing,
                            false,
                            Some(Box::new(move |cx, r| {
                                cx.painter.shadows(r, Corners::all(card_rad), &shadows);
                                cx.painter.rrect(r, Corners::all(card_rad), c_bg, 1.5, c_bd);
                            })),
                        );
                        if let Some((t_lbl, t_tone)) = tag {
                            ui.begin(Style { dir: Dir::Row, width: Size::FILL, ..Default::default() }, None, Sense::NONE, CursorIcon::Grabbing, false, None);
                            ui.badge(t_lbl, t_tone);
                            ui.end();
                        }
                        let st_t = ui.text_style(TextRole::BodyStrong);
                        ui.text_leaf(title, st_t, fg_c, true, false, Style { width: Size::FILL, ..Default::default() });
                        if meta.is_some() || assignee.is_some() {
                            ui.begin(Style { dir: Dir::Row, width: Size::FILL, align: Align::Center, ..Default::default() }, None, Sense::NONE, CursorIcon::Grabbing, false, None);
                            if let Some(m) = meta {
                                let st_m = ui.text_style(TextRole::Mono);
                                ui.text_leaf(m, st_m, meta_c, false, false, Style::default());
                            }
                            ui.spacer();
                            if let Some(ini) = assignee {
                                ui.avatar(&ini, ci, 22.0, None);
                            }
                            ui.end();
                        }
                        ui.end();
                    });
                }
            }
        }
        // Keep a card that just moved in view.
        if let Some((ci, _)) = moved {
            if let Some(r) = cards.get(ci).and_then(|c| self.rect_of(id.with(("card", &c.id)))) {
                self.scroll_row_reveal(sx.id, r);
            }
        }
        moved
    }

    #[allow(clippy::too_many_arguments)]
    fn kanban_board(
        &mut self,
        id: crate::Id,
        cols: &[KanbanCol],
        cards: &mut [KanbanCard],
        n_cols: usize,
        col_min: f32,
        well_rad: f32,
        card_rad: f32,
        moved: &mut Option<(usize, usize)>,
        drag: &mut KanbanDrag,
        target_col: Option<usize>,
    ) {
        let mo = self.motion();
        self.begin(
            Style { dir: Dir::Row, width: Size::FILL, gap: 12.0, align: Align::Stretch, ..Default::default() },
            Some(id),
            Sense::NONE,
            CursorIcon::Default,
            false,
            None,
        );

        let dragged_from = if drag.dragging { drag.card.and_then(|ci| cards.get(ci)).map(|c| c.col) } else { None };
        for (col_idx, col_spec) in cols.iter().enumerate() {
            let col_id = id.with(("col", col_idx));
            let is_drop = drag.dragging && target_col == Some(col_idx) && dragged_from != Some(col_idx);
            let drop_t = self.fade(col_id, 0, is_drop, mo.hover_in, mo.hover_out, Ease::Out);
            let count = cards.iter().filter(|c| c.col == col_idx).count();
            let well_bg = self.color(Token::SurfaceMuted).multiply_alpha(0.55).mix(self.color(Token::AccentSubtle).multiply_alpha(0.55), drop_t);
            let well_bd = self.color(Token::BorderSubtle).mix(self.color(Token::Accent), drop_t);
            let dot_c = self.color(col_dot_token(col_spec.tone));
            let hdr_fg = self.color(Token::Foreground);
            let cnt_bg = self.color(Token::Surface);
            let cnt_fg = self.color(Token::TextSecondary);

            self.begin(
                Style {
                    dir: Dir::Column,
                    width: Size::FILL,
                    min: vec2(col_min, 0.0),
                    pad: Sides::all(10.0),
                    gap: 8.0,
                    ..Default::default()
                },
                Some(col_id),
                Sense::NONE,
                CursorIcon::Default,
                false,
                Some(Box::new(move |cx, r| {
                    cx.painter.rrect(r, Corners::all(well_rad), well_bg, 1.0 + 0.5 * drop_t, well_bd);
                })),
            );

            // Column header.
            self.begin(
                Style { dir: Dir::Row, width: Size::FILL, pad: Sides::xy(4.0, 2.0), gap: 7.0, align: Align::Center, ..Default::default() },
                None,
                Sense::NONE,
                CursorIcon::Default,
                false,
                None,
            );
            self.leaf(
                Style::default(),
                vec2(8.0, 8.0),
                None,
                Sense::NONE,
                CursorIcon::Default,
                Some(Box::new(move |cx, r| cx.painter.circle(r.center(), 4.0, dot_c, 0.0, Color::TRANSPARENT))),
            );
            let st_col = self.text_style(TextRole::BodyStrong);
            self.text_leaf(col_spec.title.clone(), st_col, hdr_fg, false, true, Style { width: Size::FILL, ..Default::default() });
            let mut st_cnt = self.text_style(TextRole::Caption);
            st_cnt.tabular = true;
            st_cnt.weight = 600;
            self.begin(
                Style { pad: Sides::xy(6.5, 1.5), ..Default::default() },
                None,
                Sense::NONE,
                CursorIcon::Default,
                false,
                Some(Box::new(move |cx, r| cx.painter.rrect(r, Corners::all(r.height() * 0.5), cnt_bg, 1.0, well_bd))),
            );
            self.text_leaf(count.to_string(), st_cnt, cnt_fg, false, false, Style::default());
            self.end();
            self.end();

            // Cards belonging to this column.
            for (ci, card) in cards.iter_mut().enumerate() {
                if card.col != col_idx {
                    continue;
                }
                let cid = id.with(("card", &card.id));
                let prev_id = cid.with("mv_l");
                let next_id = cid.with("mv_r");

                let card_sense = Sense { click: true, drag: true, focusable: true, scroll: false };
                let cix = self.interact(cid, card_sense, false);
                let can_left = col_idx > 0;
                let can_right = col_idx + 1 < n_cols;
                let l_ix = self.interact(prev_id, if can_left { Sense { click: true, drag: false, focusable: false, scroll: false } } else { Sense::NONE }, false);
                let r_ix = self.interact(next_id, if can_right { Sense { click: true, drag: false, focusable: false, scroll: false } } else { Sense::NONE }, false);

                if cix.press_started && !l_ix.press_started && !r_ix.press_started {
                    if let Some(p) = cix.pointer {
                        drag.card = Some(ci);
                        drag.start = p;
                        drag.grab = p - cix.rect.min;
                        drag.width = cix.rect.width();
                        drag.dragging = false;
                    }
                }
                if can_left && l_ix.clicked {
                    card.col = col_idx - 1;
                    *moved = Some((ci, card.col));
                } else if can_right && r_ix.clicked {
                    card.col = col_idx + 1;
                    *moved = Some((ci, card.col));
                }

                let is_being_dragged = drag.dragging && drag.card == Some(ci);
                let any_hov = !drag.dragging && (cix.hovered || l_ix.hovered || r_ix.hovered);
                let h = self.fade(cid, 0, any_hov, mo.hover_in, mo.hover_out, Ease::Linear);
                let lift = self.spring(cid, 1, if any_hov { 1.0 } else { 0.0 }, mo.snappy);
                let (ring_a, ring_gap) = self.focus_anim(&cix);

                let c_bg = if is_being_dragged { self.color(Token::Surface).multiply_alpha(0.35) } else { self.color(Token::Surface) };
                let c_bd = if is_being_dragged { self.color(Token::Accent).multiply_alpha(0.45) } else { self.color(Token::BorderSubtle).mix(self.color(Token::BorderStrong), h) };
                let ring_c = self.color(Token::FocusRing);
                let shadows = if is_being_dragged { vec![] } else { Elevation::Level1.shadows(self.theme.darkness(), self.color(Token::ShadowInk)) };
                let fg_c = self.color(Token::Foreground).multiply_alpha(if is_being_dragged { 0.35 } else { 1.0 });
                let meta_c = self.color(Token::TextMuted).multiply_alpha(if is_being_dragged { 0.35 } else { 1.0 });
                let btn_hov_l = self.color(Token::Hover).multiply_alpha(if l_ix.hovered { 1.0 } else { 0.0 });
                let btn_hov_r = self.color(Token::Hover).multiply_alpha(if r_ix.hovered { 1.0 } else { 0.0 });
                let arrow_l_c = if can_left { self.color(Token::TextSecondary) } else { self.color(Token::TextDisabled).multiply_alpha(0.45) };
                let arrow_r_c = if can_right { self.color(Token::TextSecondary) } else { self.color(Token::TextDisabled).multiply_alpha(0.45) };

                self.a11y(cid, || {
                    A11y::new(Role::Button)
                        .label(format!("{}, {}", card.title, col_spec.title))
                        .description("Drag or press Left and Right arrows to move across columns.")
                });
                self.begin(
                    Style {
                        dir: Dir::Column,
                        width: Size::FILL,
                        pad: Sides::all(11.0),
                        gap: 8.0,
                        ..Default::default()
                    },
                    Some(cid),
                    card_sense,
                    if is_being_dragged { CursorIcon::Grabbing } else { CursorIcon::Grab },
                    false,
                    Some(Box::new(move |cx, r| {
                        let lifted = Rect::from_xywh(r.min.x, r.min.y - lift * 1.0, r.width(), r.height());
                        cx.painter.shadows(lifted, Corners::all(card_rad), &shadows);
                        cx.painter.rrect(lifted, Corners::all(card_rad), c_bg, 1.0, c_bd);
                        if ring_a > 0.0 {
                            cx.defer(lifted, Box::new(move |cx, r| cx.focus_ring(r, card_rad, ring_a, ring_gap, ring_c)));
                        }
                    })),
                );

                // Top row: tag badge + move arrows.
                self.begin(
                    Style { dir: Dir::Row, width: Size::FILL, gap: 4.0, align: Align::Center, ..Default::default() },
                    None,
                    Sense::NONE,
                    CursorIcon::Default,
                    false,
                    None,
                );
                if let Some((ref t_lbl, t_tone)) = card.tag {
                    self.badge(t_lbl, t_tone);
                }
                self.spacer();
                self.leaf(
                    Style::default(),
                    vec2(20.0, 20.0),
                    Some(prev_id),
                    if can_left { Sense { click: true, drag: false, focusable: false, scroll: false } } else { Sense::NONE },
                    if can_left { CursorIcon::Pointer } else { CursorIcon::Default },
                    Some(Box::new(move |cx, r| {
                        if btn_hov_l.a > 0.0 {
                            cx.painter.rrect(r, Corners::all(5.0), btn_hov_l, 0.0, Color::TRANSPARENT);
                        }
                        draw_chevron(&mut cx.painter, r.center(), 3.6, PI, 1.5, arrow_l_c);
                    })),
                );
                self.leaf(
                    Style::default(),
                    vec2(20.0, 20.0),
                    Some(next_id),
                    if can_right { Sense { click: true, drag: false, focusable: false, scroll: false } } else { Sense::NONE },
                    if can_right { CursorIcon::Pointer } else { CursorIcon::Default },
                    Some(Box::new(move |cx, r| {
                        if btn_hov_r.a > 0.0 {
                            cx.painter.rrect(r, Corners::all(5.0), btn_hov_r, 0.0, Color::TRANSPARENT);
                        }
                        draw_chevron(&mut cx.painter, r.center(), 3.6, 0.0, 1.5, arrow_r_c);
                    })),
                );
                self.end();

                // Card title.
                let st_t = self.text_style(TextRole::BodyStrong);
                self.text_leaf(card.title.clone(), st_t, fg_c, true, false, Style { width: Size::FILL, ..Default::default() });

                // Footer: ID/meta + assignee avatar.
                if card.meta.is_some() || card.assignee.is_some() {
                    self.begin(
                        Style { dir: Dir::Row, width: Size::FILL, align: Align::Center, ..Default::default() },
                        None,
                        Sense::NONE,
                        CursorIcon::Default,
                        false,
                        None,
                    );
                    if let Some(ref m) = card.meta {
                        let st_m = self.text_style(TextRole::Mono);
                        self.text_leaf(m.clone(), st_m, meta_c, false, false, Style::default());
                    }
                    self.spacer();
                    if let Some(ref ini) = card.assignee {
                        self.avatar(ini, ci, 22.0, None);
                    }
                    self.end();
                }

                self.end(); // card
            }

            if is_drop {
                let ind_c = self.color(Token::Accent).multiply_alpha(drop_t);
                self.leaf(
                    Style { width: Size::FILL, ..Default::default() },
                    vec2(40.0, 3.0),
                    None,
                    Sense::NONE,
                    CursorIcon::Default,
                    Some(Box::new(move |cx, r| cx.painter.rrect(r, Corners::all(1.5), ind_c, 0.0, Color::TRANSPARENT))),
                );
            }

            self.end(); // column well
        }

        self.end(); // board
    }
}

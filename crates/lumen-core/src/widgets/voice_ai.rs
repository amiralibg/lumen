//! Voice AI widgets:
//! - [`Ui::voice_recorder`] (live audio recorder with meter bars, timer, pause/stop/discard/send)
//! - [`Ui::voice_note`] (compact voice-message player with scrubbable waveform, speed toggle, transcript)
//! - [`Ui::voice_session`] (live conversational AI voice orb with phase rings, captions, mute/interrupt/end)

use std::f32::consts::TAU;

use crate::a11y::{A11y, Role};
use crate::anim::Ease;
use crate::input::{CursorIcon, Key};
use crate::layout::{Align, Dir, Justify, Size, Style};
use crate::math::{vec2, Corners, Rect, Sides};
use crate::theme::{ControlSize, TextRole, Token};
use crate::ui::{Response, Sense, Ui};
use crate::Color;

use super::{blend3, key_activate};

fn fmt_mmss(secs: f32) -> String {
    let total = secs.max(0.0).floor() as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

// =========================================================== VoiceRecorder

/// Lifecycle state of a [`Ui::voice_recorder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VoiceRecorderState {
    #[default]
    Idle,
    Recording,
    Paused,
    Recorded,
}

/// Actions emitted on the frame they occur by [`Ui::voice_recorder`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceRecorderOut {
    pub started: bool,
    pub paused: bool,
    pub stopped: bool,
    pub discarded: bool,
    pub sent: bool,
}

/// Builder for [`Ui::voice_recorder`].
pub struct VoiceRecorder<'u, 'a> {
    ui: &'u mut Ui,
    key: String,
    state: &'u mut VoiceRecorderState,
    elapsed: &'u mut f32,
    levels: &'a [f32],
    title: Option<String>,
    disabled: bool,
}

impl<'u, 'a> VoiceRecorder<'u, 'a> {
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = Some(t.into());
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }

    /// Render the recorder and return any action triggered this frame.
    pub fn show(self) -> VoiceRecorderOut {
        let VoiceRecorder { ui, key, state, elapsed, levels, title, disabled } = self;
        let id = ui.make_id(("voice_recorder", &key));
        let mo = ui.motion();
        let reduced = ui.reduced_motion();
        let mut out = VoiceRecorderOut::default();

        if *state == VoiceRecorderState::Recording && !disabled {
            *elapsed += ui.dt().min(0.1);
            if !reduced {
                ui.request_repaint_after(0.016);
            }
        }

        let r_card = ui.look().card.radius;
        let card_bg = ui.color(Token::Surface);
        let card_bd = ui.color(Token::BorderSubtle);
        let rec_c = ui.color(Token::Danger);
        let accent = ui.color(Token::Accent);
        let track = ui.color(Token::Track);
        let fg = ui.color(Token::Foreground);
        let muted = ui.color(Token::TextMuted);
        let now = ui.time() as f32;

        let active_t = ui.fade(id, 0, *state == VoiceRecorderState::Recording, mo.hover_in, mo.hover_out, Ease::Out);
        let pulse = if *state == VoiceRecorderState::Recording && !reduced {
            0.55 + 0.45 * (now * 4.2).sin()
        } else {
            1.0
        };

        let header_lbl = title.unwrap_or_else(|| match *state {
            VoiceRecorderState::Idle => "Voice memo".into(),
            VoiceRecorderState::Recording => "Recording…".into(),
            VoiceRecorderState::Paused => "Paused".into(),
            VoiceRecorderState::Recorded => "Ready to send".into(),
        });

        ui.a11y(id, || A11y::new(Role::Group).label(&header_lbl).disabled(disabled));
        ui.begin(
            Style { dir: Dir::Column, width: Size::FILL, pad: Sides::xy(14.0, 12.0), gap: 10.0, ..Default::default() },
            Some(id),
            Sense::NONE,
            CursorIcon::Default,
            false,
            Some(Box::new(move |cx, r| {
                cx.painter.rrect(r, Corners::all(r_card), card_bg, 1.0, card_bd);
            })),
        );

        // Header: status dot + title + tabular elapsed timer.
        ui.begin(
            Style { dir: Dir::Row, width: Size::FILL, gap: 8.0, align: Align::Center, ..Default::default() },
            None,
            Sense::NONE,
            CursorIcon::Default,
            false,
            None,
        );
        let dot_c = match *state {
            VoiceRecorderState::Recording => rec_c.multiply_alpha(pulse),
            VoiceRecorderState::Paused => ui.color(Token::Warning),
            VoiceRecorderState::Recorded => ui.color(Token::Success),
            VoiceRecorderState::Idle => muted.multiply_alpha(0.5),
        };
        let dot_halo = if *state == VoiceRecorderState::Recording { rec_c.multiply_alpha(0.24 * pulse) } else { Color::TRANSPARENT };
        ui.leaf(
            Style::default(),
            vec2(12.0, 12.0),
            None,
            Sense::NONE,
            CursorIcon::Default,
            Some(Box::new(move |cx, r| {
                if dot_halo.a > 0.01 {
                    cx.painter.circle(r.center(), 6.0, dot_halo, 0.0, Color::TRANSPARENT);
                }
                cx.painter.circle(r.center(), 3.5, dot_c, 0.0, Color::TRANSPARENT);
            })),
        );
        let st_title = ui.text_style(TextRole::BodyStrong);
        ui.text_leaf(header_lbl, st_title, fg, false, true, Style { width: Size::FILL, ..Default::default() });
        let mut st_time = ui.text_style(TextRole::Mono);
        st_time.tabular = true;
        st_time.weight = 600;
        let time_col = if *state == VoiceRecorderState::Recording { rec_c } else { muted };
        ui.text_leaf(fmt_mmss(*elapsed), st_time, time_col, false, false, Style::default());
        ui.end();

        // Live level meter strip.
        let bars_n = 28usize;
        let samples: Vec<f32> = (0..bars_n)
            .map(|i| {
                let base = if !levels.is_empty() {
                    levels[i * levels.len() / bars_n].clamp(0.08, 1.0)
                } else {
                    0.18
                };
                match *state {
                    VoiceRecorderState::Idle => 0.14,
                    VoiceRecorderState::Recording if !reduced => {
                        let wave = 0.55 + 0.45 * (now * 6.0 + i as f32 * 0.55).sin();
                        (base * 0.65 + wave * 0.45).clamp(0.12, 1.0)
                    }
                    VoiceRecorderState::Recording | VoiceRecorderState::Paused | VoiceRecorderState::Recorded => base.clamp(0.14, 1.0),
                }
            })
            .collect();
        let bar_fill = track.mix(rec_c.mix(accent, 0.25), active_t);
        let bar_idle = if *state == VoiceRecorderState::Recorded { accent.multiply_alpha(0.75) } else { track };
        let well_bg = ui.color(Token::SurfaceMuted).multiply_alpha(0.6);
        let is_rec = *state == VoiceRecorderState::Recording;

        ui.leaf(
            Style { width: Size::FILL, ..Default::default() },
            vec2(200.0, 40.0),
            None,
            Sense::NONE,
            CursorIcon::Default,
            Some(Box::new(move |cx, r| {
                cx.painter.rrect(r, Corners::all(8.0), well_bg, 0.0, Color::TRANSPARENT);
                let pad_x = 10.0;
                let inner_w = (r.width() - pad_x * 2.0).max(16.0);
                let step = inner_w / bars_n as f32;
                let bw = (step * 0.54).clamp(2.0, 4.5);
                let max_h = (r.height() - 10.0).max(8.0);
                let cy = r.center().y;
                for (i, &amp) in samples.iter().enumerate() {
                    let bh = (amp * max_h).max(4.0);
                    let x = r.min.x + pad_x + i as f32 * step + (step - bw) * 0.5;
                    let col = if is_rec { bar_fill } else { bar_idle };
                    cx.painter.rrect_unsnapped(Rect::from_xywh(x, cy - bh * 0.5, bw, bh), Corners::all(bw * 0.5), [col; 2], 0.0, Color::TRANSPARENT);
                }
            })),
        );

        // Action bar.
        ui.begin(
            Style { dir: Dir::Row, width: Size::FILL, gap: 8.0, align: Align::Center, ..Default::default() },
            None,
            Sense::NONE,
            CursorIcon::Default,
            false,
            None,
        );
        match *state {
            VoiceRecorderState::Idle => {
                if ui.scope((id, "rec"), |ui| ui.button("Record").primary().icon("mic").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Recording;
                    *elapsed = 0.0;
                    out.started = true;
                }
                ui.spacer();
                let st_h = ui.text_style(TextRole::Caption);
                ui.text_leaf("Click to start recording", st_h, muted, false, true, Style::default());
            }
            VoiceRecorderState::Recording => {
                if ui.scope((id, "pause"), |ui| ui.button("Pause").icon("pause").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Paused;
                    out.paused = true;
                }
                if ui.scope((id, "stop"), |ui| ui.button("Stop").danger().icon("square").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Recorded;
                    out.stopped = true;
                }
                ui.spacer();
                if ui.scope((id, "discard"), |ui| ui.icon_button("trash-2").ghost().small().tooltip("Discard recording").disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Idle;
                    *elapsed = 0.0;
                    out.discarded = true;
                }
            }
            VoiceRecorderState::Paused => {
                if ui.scope((id, "resume"), |ui| ui.button("Resume").primary().icon("mic").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Recording;
                    out.started = true;
                }
                if ui.scope((id, "done"), |ui| ui.button("Finish").icon("check").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Recorded;
                    out.stopped = true;
                }
                ui.spacer();
                if ui.scope((id, "discard"), |ui| ui.icon_button("trash-2").ghost().small().tooltip("Discard recording").disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Idle;
                    *elapsed = 0.0;
                    out.discarded = true;
                }
            }
            VoiceRecorderState::Recorded => {
                if ui.scope((id, "send"), |ui| ui.button("Send voice note").primary().icon("send").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    out.sent = true;
                }
                if ui.scope((id, "re_rec"), |ui| ui.button("Re-record").ghost().icon("rotate-ccw").size(ControlSize::Sm).disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Recording;
                    *elapsed = 0.0;
                    out.started = true;
                }
                ui.spacer();
                if ui.scope((id, "discard"), |ui| ui.icon_button("trash-2").ghost().small().tooltip("Discard recording").disabled(disabled).clicked()) {
                    *state = VoiceRecorderState::Idle;
                    *elapsed = 0.0;
                    out.discarded = true;
                }
            }
        }
        ui.end();

        ui.end();
        out
    }
}

// =============================================================== VoiceNote

#[derive(Default)]
struct VoiceNoteMem {
    show_transcript: bool,
}

/// Builder for [`Ui::voice_note`]: a compact voice-message player bubble with
/// scrubbable waveform, speed toggle (`1×`, `1.5×`, `2×`), and optional
/// transcript disclosure.
pub struct VoiceNote<'u, 'a> {
    ui: &'u mut Ui,
    key: String,
    peaks: &'a [f32],
    playing: &'u mut bool,
    progress: &'u mut f32,
    duration_secs: f32,
    speed: Option<&'u mut f32>,
    author: Option<String>,
    transcript: Option<String>,
}

impl<'u, 'a> VoiceNote<'u, 'a> {
    pub fn author(mut self, a: impl Into<String>) -> Self {
        self.author = Some(a.into());
        self
    }
    pub fn transcript(mut self, t: impl Into<String>) -> Self {
        self.transcript = Some(t.into());
        self
    }
    pub fn speed(mut self, speed: &'u mut f32) -> Self {
        self.speed = Some(speed);
        self
    }

    pub fn show(self) -> Response {
        let VoiceNote { ui, key, peaks, playing, progress, duration_secs, mut speed, author, transcript } = self;
        let id = ui.make_id(("voice_note", &key));
        let play_id = id.with("play");
        let scrub_id = id.with("scrub");
        let speed_id = id.with("speed");
        let mo = ui.motion();
        let dur = duration_secs.max(1.0);
        let cur_speed = speed.as_deref().copied().unwrap_or(1.0).clamp(0.5, 3.0);

        *progress = progress.clamp(0.0, 1.0);
        let before = *progress;
        if *playing {
            let dt = ui.dt().min(0.1);
            *progress += (dt * cur_speed) / dur;
            if *progress >= 1.0 {
                *progress = 0.0;
                *playing = false;
            } else {
                ui.request_repaint_after(0.016);
            }
        }

        // Play / pause button interaction.
        let pix = ui.interact(play_id, Sense::CLICK, false);
        let (pk_act, pk_held) = key_activate(ui, &pix, true);
        if pix.clicked || pk_act {
            *playing = !*playing;
        }
        let (ph, pp) = ui.state_weights(&pix, pk_held);
        let p_squash = ui.spring(play_id, 0, if pix.pressed || pk_held { 0.92 } else { 1.0 }, mo.bouncy);
        let (p_ra, p_rg) = ui.focus_anim(&pix);

        // Waveform scrubber interaction (pointer drag + arrows + a11y step).
        let sc_sense = Sense { click: true, drag: true, focusable: true, scroll: false };
        let sc_ix = ui.interact(scrub_id, sc_sense, false);
        if sc_ix.press_started || sc_ix.held {
            if let Some(p) = sc_ix.pointer {
                let r = sc_ix.rect;
                if r.width() > 1.0 {
                    *progress = ((p.x - r.min.x) / r.width()).clamp(0.0, 1.0);
                }
            }
        }
        if sc_ix.focused {
            for (k, m, _) in ui.keys_for(scrub_id) {
                let step = if m.shift { 0.15 } else { 0.05 };
                match k {
                    Key::ArrowLeft | Key::ArrowDown => *progress = (*progress - step).clamp(0.0, 1.0),
                    Key::ArrowRight | Key::ArrowUp => *progress = (*progress + step).clamp(0.0, 1.0),
                    Key::Home => *progress = 0.0,
                    Key::End => *progress = 1.0,
                    Key::Space => *playing = !*playing,
                    _ => {}
                }
            }
        }
        let (a_st, a_set) = ui.a11y_step(scrub_id);
        if a_st != 0 {
            *progress = (*progress + a_st.signum() as f32 * 0.05).clamp(0.0, 1.0);
        } else if let Some(v) = a_set {
            *progress = (v as f32 / 100.0).clamp(0.0, 1.0);
        }
        let (sc_ra, sc_rg) = ui.focus_anim(&sc_ix);

        let r_card = ui.look().card.radius;
        let card_bg = ui.color(Token::Surface);
        let card_bd = ui.color(Token::BorderSubtle);
        let p_fill = blend3(ui.color(Token::Accent), ui.color(Token::AccentHover), ui.color(Token::AccentPressed), ph, pp);
        let p_fg = ui.color(Token::AccentForeground);
        let ring = ui.color(Token::FocusRing);
        let played_c = ui.color(Token::Accent);
        let unplayed_c = ui.color(Token::Track);
        let fg = ui.color(Token::Foreground);
        let muted = ui.color(Token::TextMuted);

        ui.begin(
            Style { dir: Dir::Column, width: Size::FILL, pad: Sides::xy(12.0, 10.0), gap: 8.0, ..Default::default() },
            Some(id),
            Sense::NONE,
            CursorIcon::Default,
            false,
            Some(Box::new(move |cx, r| {
                cx.painter.rrect(r, Corners::all(r_card), card_bg, 1.0, card_bd);
            })),
        );

        // Main player row: play circle + waveform scrubber + time + speed pill.
        ui.begin(
            Style { dir: Dir::Row, width: Size::FILL, gap: 10.0, align: Align::Center, ..Default::default() },
            None,
            Sense::NONE,
            CursorIcon::Default,
            false,
            None,
        );
        let is_play = *playing;
        ui.a11y(play_id, || A11y::new(Role::Button).label(if is_play { "Pause voice note" } else { "Play voice note" }));
        ui.leaf(
            Style::default(),
            vec2(32.0, 32.0),
            Some(play_id),
            Sense::CLICK,
            CursorIcon::Pointer,
            Some(Box::new(move |cx, r| {
                cx.painter.circle(r.center(), 16.0 * p_squash, p_fill, 0.0, Color::TRANSPARENT);
                cx.icon(if is_play { "pause" } else { "play" }, r.center() + vec2(if is_play { 0.0 } else { 1.0 }, 0.0), 14.0, p_fg);
                if p_ra > 0.0 {
                    cx.defer(r, Box::new(move |cx, rr| cx.focus_ring(rr, 16.0, p_ra, p_rg, ring)));
                }
            })),
        );

        let prog = *progress;
        let peaks_vec: Vec<f32> = if peaks.is_empty() { vec![0.35; 24] } else { peaks.to_vec() };
        ui.a11y(scrub_id, || {
            A11y::new(Role::Slider)
                .label("Voice note playback position")
                .numeric((prog * 100.0).round() as f64, 0.0, 100.0, Some(5.0))
                .value(format!("{} of {}", fmt_mmss(prog * dur), fmt_mmss(dur)))
        });
        ui.leaf(
            Style { width: Size::FILL, ..Default::default() },
            vec2(120.0, 28.0),
            Some(scrub_id),
            sc_sense,
            CursorIcon::Pointer,
            Some(Box::new(move |cx, r| {
                let n = peaks_vec.len().max(1);
                let step = r.width() / n as f32;
                let bw = (step * 0.56).clamp(2.0, 4.0);
                let max_h = (r.height() - 4.0).max(8.0);
                let cy = r.center().y;
                for (i, &pk) in peaks_vec.iter().enumerate() {
                    let frac = (i as f32 + 0.5) / n as f32;
                    let col = if frac <= prog { played_c } else { unplayed_c };
                    let bh = (pk.clamp(0.14, 1.0) * max_h).max(4.0);
                    let x = r.min.x + i as f32 * step + (step - bw) * 0.5;
                    cx.painter.rrect_unsnapped(Rect::from_xywh(x, cy - bh * 0.5, bw, bh), Corners::all(bw * 0.5), [col; 2], 0.0, Color::TRANSPARENT);
                }
                if sc_ra > 0.0 {
                    cx.defer(r, Box::new(move |cx, rr| cx.focus_ring(rr, 6.0, sc_ra, sc_rg, ring)));
                }
            })),
        );

        let mut st_t = ui.text_style(TextRole::Mono);
        st_t.size = (st_t.size - 1.0).max(11.0);
        st_t.tabular = true;
        let shown_secs = if *playing || *progress > 0.0 { *progress * dur } else { dur };
        ui.text_leaf(fmt_mmss(shown_secs), st_t, muted, false, false, Style::default());

        if let Some(sp) = speed.as_deref_mut() {
            let sp_lbl = if (*sp - 1.5).abs() < 0.05 { "1.5×" } else if *sp >= 1.9 { "2×" } else { "1×" };
            let sp_ix = ui.interact(speed_id, Sense::CLICK, false);
            let (sp_act, _) = key_activate(ui, &sp_ix, true);
            if sp_ix.clicked || sp_act {
                *sp = if *sp < 1.25 { 1.5 } else if *sp < 1.75 { 2.0 } else { 1.0 };
            }
            let sh = ui.fade(speed_id, 0, sp_ix.hovered, mo.hover_in, mo.hover_out, Ease::Linear);
            let (s_ra, s_rg) = ui.focus_anim(&sp_ix);
            let sp_bg = ui.color(Token::SurfaceMuted).mix(ui.color(Token::Hover), sh);
            let sp_bd = ui.color(Token::BorderSubtle);
            let mut st_sp = ui.text_style(TextRole::Caption);
            st_sp.tabular = true;
            st_sp.weight = 600;
            let g = ui.galley(sp_lbl, &st_sp);
            ui.a11y(speed_id, || A11y::new(Role::Button).label(format!("Playback speed {sp_lbl}")));
            ui.leaf(
                Style::default(),
                vec2((g.width + 12.0).max(32.0), 22.0),
                Some(speed_id),
                Sense::CLICK,
                CursorIcon::Pointer,
                Some(Box::new(move |cx, r| {
                    cx.painter.rrect(r, Corners::all(11.0), sp_bg, 1.0, sp_bd);
                    cx.painter.text(cx.text, &g, vec2((r.center().x - g.width * 0.5).round(), (r.center().y - g.height * 0.5).round()), fg);
                    if s_ra > 0.0 {
                        cx.defer(r, Box::new(move |cx, rr| cx.focus_ring(rr, 11.0, s_ra, s_rg, ring)));
                    }
                })),
            );
        }
        ui.end();

        // Optional metadata & transcript toggle.
        if author.is_some() || transcript.is_some() {
            ui.begin(
                Style { dir: Dir::Row, width: Size::FILL, gap: 8.0, align: Align::Center, ..Default::default() },
                None,
                Sense::NONE,
                CursorIcon::Default,
                false,
                None,
            );
            if let Some(a) = author {
                let st_a = ui.text_style(TextRole::Caption);
                ui.text_leaf(a, st_a, muted, false, true, Style::default());
            }
            ui.spacer();
            if transcript.is_some() {
                let tid = id.with("tr_toggle");
                let open = ui.mem::<VoiceNoteMem>(id).show_transcript;
                let tix = ui.interact(tid, Sense::CLICK, false);
                let (tk_act, _) = key_activate(ui, &tix, true);
                if tix.clicked || tk_act {
                    ui.mem::<VoiceNoteMem>(id).show_transcript = !open;
                }
                let open_now = ui.mem::<VoiceNoteMem>(id).show_transcript;
                let tc = ui.color(Token::AccentStrong);
                let st_tr = ui.text_style(TextRole::Caption);
                let lbl = if open_now { "Hide transcript" } else { "Transcript" };
                ui.a11y(tid, || A11y::new(Role::Button).label(lbl).expanded(open_now));
                ui.begin(Style { dir: Dir::Row, gap: 4.0, align: Align::Center, ..Default::default() }, Some(tid), Sense::CLICK, CursorIcon::Pointer, false, None);
                ui.text_leaf(lbl, st_tr, tc, false, false, Style::default());
                ui.end();
            }
            ui.end();
        }
        if let Some(tr) = transcript {
            if ui.mem::<VoiceNoteMem>(id).show_transcript {
                let div = ui.color(Token::BorderSubtle);
                ui.leaf(Style { width: Size::FILL, ..Default::default() }, vec2(0.0, 1.0), None, Sense::NONE, CursorIcon::Default, Some(Box::new(move |cx, r| cx.painter.rect(r, div))));
                let st_tr = ui.text_style(TextRole::Body);
                let sec = ui.color(Token::TextSecondary);
                ui.text_leaf(tr, st_tr, sec, true, false, Style { width: Size::FILL, ..Default::default() });
            }
        }

        ui.end();
        let changed = (*progress - before).abs() > 1e-4 || pix.clicked || pk_act;
        Response { id, rect: ui.rect_of(id).unwrap_or_default(), hovered: pix.hovered || sc_ix.hovered, clicked: pix.clicked, changed, focused: pix.focused || sc_ix.focused }
    }
}

// ============================================================ VoiceSession

/// Active conversational phase of a [`Ui::voice_session`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VoiceSessionPhase {
    #[default]
    Idle,
    Listening,
    Thinking,
    Speaking,
}

impl VoiceSessionPhase {
    pub fn label(self) -> &'static str {
        match self {
            VoiceSessionPhase::Idle => "Ready",
            VoiceSessionPhase::Listening => "Listening…",
            VoiceSessionPhase::Thinking => "Thinking…",
            VoiceSessionPhase::Speaking => "Speaking",
        }
    }
}

/// Actions emitted by [`Ui::voice_session`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceSessionOut {
    pub toggled_mute: bool,
    pub interrupted: bool,
    pub ended: bool,
}

/// Builder for [`Ui::voice_session`]: a live conversational AI voice session
/// card with reactive orb rings, live captions, and mute/interrupt/end controls.
pub struct VoiceSession<'u> {
    ui: &'u mut Ui,
    key: String,
    phase: &'u mut VoiceSessionPhase,
    muted: &'u mut bool,
    level: f32,
    model: Option<String>,
    caption: Option<String>,
}

impl<'u> VoiceSession<'u> {
    pub fn model(mut self, m: impl Into<String>) -> Self {
        self.model = Some(m.into());
        self
    }
    pub fn caption(mut self, c: impl Into<String>) -> Self {
        self.caption = Some(c.into());
        self
    }

    pub fn show(self) -> VoiceSessionOut {
        let VoiceSession { ui, key, phase, muted, level, model, caption } = self;
        let id = ui.make_id(("voice_session", &key));
        let mo = ui.motion();
        let reduced = ui.reduced_motion();
        let mut out = VoiceSessionOut::default();

        let active = *phase != VoiceSessionPhase::Idle && !*muted;
        if active && !reduced {
            ui.request_repaint_after(0.016);
        }

        let r_card = ui.look().card.radius;
        let card_bg = ui.color(Token::Surface);
        let card_bd = ui.color(Token::BorderSubtle);
        let fg = ui.color(Token::Foreground);
        let muted_c = ui.color(Token::TextMuted);
        let sec_c = ui.color(Token::TextSecondary);
        let now = ui.time() as f32;

        let orb_col = if *muted {
            ui.color(Token::TextMuted)
        } else {
            match *phase {
                VoiceSessionPhase::Idle => ui.color(Token::BorderStrong),
                VoiceSessionPhase::Listening => ui.color(Token::Accent),
                VoiceSessionPhase::Thinking => ui.color(Token::Info),
                VoiceSessionPhase::Speaking => ui.color(Token::Success),
            }
        };
        let amp_target = if !active {
            0.0
        } else if reduced {
            level.clamp(0.15, 0.7)
        } else {
            let speed = match *phase {
                VoiceSessionPhase::Listening => 3.4,
                VoiceSessionPhase::Thinking => 5.2,
                VoiceSessionPhase::Speaking => 6.4,
                VoiceSessionPhase::Idle => 0.0,
            };
            (level.clamp(0.15, 1.0) * (0.72 + 0.28 * (now * speed).sin())).clamp(0.1, 1.0)
        };
        let amp = ui.spring(id, 0, amp_target, mo.smooth).clamp(0.0, 1.2);
        let status_lbl = if *muted { "Microphone muted" } else { phase.label() };

        ui.a11y(id, || A11y::new(Role::Group).label(format!("Voice session, {status_lbl}")));
        ui.begin(
            Style { dir: Dir::Column, width: Size::FILL, pad: Sides::all(16.0), gap: 12.0, align: Align::Center, ..Default::default() },
            Some(id),
            Sense::NONE,
            CursorIcon::Default,
            false,
            Some(Box::new(move |cx, r| {
                cx.painter.rrect(r, Corners::all(r_card), card_bg, 1.0, card_bd);
            })),
        );

        // Top row: model badge + live status.
        ui.begin(
            Style { dir: Dir::Row, width: Size::FILL, gap: 8.0, align: Align::Center, ..Default::default() },
            None,
            Sense::NONE,
            CursorIcon::Default,
            false,
            None,
        );
        if let Some(m) = model {
            let st_m = ui.text_style(TextRole::Caption);
            ui.text_leaf(m, st_m, muted_c, false, true, Style::default());
        }
        ui.spacer();
        let tone = if *muted {
            super::Tone::Neutral
        } else {
            match *phase {
                VoiceSessionPhase::Idle => super::Tone::Neutral,
                VoiceSessionPhase::Listening => super::Tone::Accent,
                VoiceSessionPhase::Thinking => super::Tone::Info,
                VoiceSessionPhase::Speaking => super::Tone::Success,
            }
        };
        ui.badge(status_lbl, tone);
        ui.end();

        // Reactive voice orb.
        let orb_phase = *phase;
        let is_muted = *muted;
        let orb_fg = ui.color(Token::AccentForeground);
        ui.leaf(
            Style::default(),
            vec2(108.0, 108.0),
            None,
            Sense::NONE,
            CursorIcon::Default,
            Some(Box::new(move |cx, r| {
                let c = r.center();
                let base_r = 28.0 + amp * 5.0;
                if active {
                    cx.painter.circle(c, base_r + 18.0 * amp + 4.0, orb_col.multiply_alpha(0.11), 0.0, Color::TRANSPARENT);
                    cx.painter.circle(c, base_r + 9.0 * amp + 2.0, orb_col.multiply_alpha(0.22), 0.0, Color::TRANSPARENT);
                }
                cx.painter.circle(c, base_r, orb_col, 0.0, Color::TRANSPARENT);
                if orb_phase == VoiceSessionPhase::Thinking && !is_muted && !reduced {
                    let a = now * 3.8;
                    cx.painter.arc_band(c, base_r + 4.0, base_r + 6.5, a, a + TAU * 0.28, orb_col.multiply_alpha(0.75));
                }
                let ic = if is_muted {
                    "mic-off"
                } else {
                    match orb_phase {
                        VoiceSessionPhase::Idle | VoiceSessionPhase::Listening => "mic",
                        VoiceSessionPhase::Thinking => "sparkles",
                        VoiceSessionPhase::Speaking => "audio-lines",
                    }
                };
                cx.icon(ic, c, 20.0, orb_fg);
            })),
        );

        // Live caption line.
        if let Some(cap) = caption {
            let st_cap = ui.text_style(TextRole::Body);
            let n = ui.text_leaf(cap, st_cap, if active { fg } else { sec_c }, true, false, Style { width: Size::FILL, ..Default::default() });
            ui.set_text_align(n, lumen_text::TextAlign::Center);
        }

        // Control dock: Mute, Interrupt/Listen, End.
        ui.begin(
            Style { dir: Dir::Row, gap: 8.0, align: Align::Center, justify: Justify::Center, ..Default::default() },
            None,
            Sense::NONE,
            CursorIcon::Default,
            false,
            None,
        );
        if ui.scope((id, "mute"), |ui| {
            ui.button(if *muted { "Unmute" } else { "Mute" })
                .icon(if *muted { "mic-off" } else { "mic" })
                .size(ControlSize::Sm)
                .clicked()
        }) {
            *muted = !*muted;
            out.toggled_mute = true;
        }
        let mid_lbl = match *phase {
            VoiceSessionPhase::Speaking => "Interrupt",
            VoiceSessionPhase::Idle => "Start",
            _ => "Respond",
        };
        if ui.scope((id, "mid"), |ui| ui.button(mid_lbl).primary().size(ControlSize::Sm).clicked()) {
            *phase = match *phase {
                VoiceSessionPhase::Idle => VoiceSessionPhase::Listening,
                VoiceSessionPhase::Listening => VoiceSessionPhase::Thinking,
                VoiceSessionPhase::Thinking => VoiceSessionPhase::Speaking,
                VoiceSessionPhase::Speaking => {
                    out.interrupted = true;
                    VoiceSessionPhase::Listening
                }
            };
        }
        if ui.scope((id, "end"), |ui| ui.button("End").danger().icon("phone-off").size(ControlSize::Sm).clicked()) {
            *phase = VoiceSessionPhase::Idle;
            out.ended = true;
        }
        ui.end();

        ui.end();
        out
    }
}

impl Ui {
    /// Live audio recorder with level bars, elapsed timer, and record/pause/stop/send actions.
    pub fn voice_recorder<'u, 'a>(
        &'u mut self,
        key: impl Into<String>,
        state: &'u mut VoiceRecorderState,
        elapsed_secs: &'u mut f32,
        levels: &'a [f32],
    ) -> VoiceRecorder<'u, 'a> {
        VoiceRecorder { ui: self, key: key.into(), state, elapsed: elapsed_secs, levels, title: None, disabled: false }
    }

    /// Compact voice-message player bubble with scrubbable waveform, speed toggle, and optional transcript.
    pub fn voice_note<'u, 'a>(
        &'u mut self,
        key: impl Into<String>,
        peaks: &'a [f32],
        playing: &'u mut bool,
        progress: &'u mut f32,
        duration_secs: f32,
    ) -> VoiceNote<'u, 'a> {
        VoiceNote { ui: self, key: key.into(), peaks, playing, progress, duration_secs, speed: None, author: None, transcript: None }
    }

    /// Live conversational AI voice session card with reactive orb rings, live captions, and call controls.
    pub fn voice_session<'u>(
        &'u mut self,
        key: impl Into<String>,
        phase: &'u mut VoiceSessionPhase,
        muted: &'u mut bool,
        level: f32,
    ) -> VoiceSession<'u> {
        VoiceSession { ui: self, key: key.into(), phase, muted, level, model: None, caption: None }
    }
}

//! Integration tests for Kanban pointer drag-and-drop, Voice AI widgets, and
//! coverage of previously untested `Ui::*` widget methods.

use lumen_core::widgets::toast::Toast;
use lumen_core::*;

fn run_frames(ui: &mut Ui, screen: Vec2, t: &mut f64, events: Vec<Event>, mut view: impl FnMut(&mut Ui)) -> FrameOutput {
    *t += 1.0 / 60.0;
    ui.run(RawInput { screen_size: screen, time: *t, events, ..Default::default() }, |ui| view(ui))
}

#[test]
fn kanban_pointer_drag_moves_card_across_columns() {
    let mut ui = Ui::new();
    let mut t = 0.0;
    let screen = vec2(760.0, 460.0);
    let cols = [
        KanbanCol::new("Backlog", Tone::Neutral),
        KanbanCol::new("In progress", Tone::Accent),
        KanbanCol::new("Shipped", Tone::Success),
    ];
    let mut cards = vec![
        KanbanCard::new("c1", 0, "Atlas defrag").tag("GPU", Tone::Accent).meta("LUM-104").assignee("JB"),
        KanbanCard::new("c2", 1, "IME underline").meta("LUM-108"),
    ];
    let mut moved: Option<(usize, usize)> = None;

    // Settle initial layout so card & column rects exist.
    for _ in 0..3 {
        run_frames(&mut ui, screen, &mut t, vec![], |ui| {
            ui.column().fill_width().pad(16.0).show(|ui| {
                if let Some(m) = ui.kanban("board", &cols, &mut cards) {
                    moved = Some(m);
                }
            });
        });
    }

    // Grab card c1 in column 0 (left third of 760px) and drag into column 2 (right third).
    let start = vec2(120.0, 120.0);
    let mid = vec2(400.0, 130.0);
    let drop_at = vec2(620.0, 130.0);

    run_frames(
        &mut ui,
        screen,
        &mut t,
        vec![
            Event::PointerMoved(start),
            Event::PointerButton { pos: start, button: PointerButton::Primary, pressed: true },
        ],
        |ui| {
            ui.column().fill_width().pad(16.0).show(|ui| {
                ui.kanban("board", &cols, &mut cards);
            });
        },
    );
    // Drag past threshold into column 2.
    run_frames(&mut ui, screen, &mut t, vec![Event::PointerMoved(mid)], |ui| {
        ui.column().fill_width().pad(16.0).show(|ui| {
            ui.kanban("board", &cols, &mut cards);
        });
    });
    run_frames(&mut ui, screen, &mut t, vec![Event::PointerMoved(drop_at)], |ui| {
        ui.column().fill_width().pad(16.0).show(|ui| {
            ui.kanban("board", &cols, &mut cards);
        });
    });
    // Release pointer in column 2.
    run_frames(
        &mut ui,
        screen,
        &mut t,
        vec![Event::PointerButton { pos: drop_at, button: PointerButton::Primary, pressed: false }],
        |ui| {
            ui.column().fill_width().pad(16.0).show(|ui| {
                if let Some(m) = ui.kanban("board", &cols, &mut cards) {
                    moved = Some(m);
                }
            });
        },
    );

    assert_eq!(cards[0].col, 2, "card c1 should drop into Shipped column");
    assert_eq!(moved, Some((0, 2)));
}

#[test]
fn voice_ai_widgets_interact_a11y_and_settle_under_reduced_motion() {
    let mut ui = Ui::new();
    ui.set_accessibility(true);
    ui.set_reduced_motion(true);
    let mut t = 0.0;
    let screen = vec2(520.0, 720.0);

    struct Vs {
        rec_state: VoiceRecorderState,
        rec_elapsed: f32,
        note_playing: bool,
        note_progress: f32,
        note_speed: f32,
        session_phase: VoiceSessionPhase,
        session_muted: bool,
    }
    let mut s = Vs {
        rec_state: VoiceRecorderState::Idle,
        rec_elapsed: 0.0,
        note_playing: false,
        note_progress: 0.25,
        note_speed: 1.0,
        session_phase: VoiceSessionPhase::Idle,
        session_muted: false,
    };
    let levels = [0.2, 0.5, 0.8, 0.4, 0.6];

    let mut step = |ui: &mut Ui, s: &mut Vs, evs: Vec<Event>| {
        run_frames(ui, screen, &mut t, evs, |ui| {
            ui.column().fill_width().pad(12.0).gap(12.0).show(|ui| {
                ui.voice_recorder("vr", &mut s.rec_state, &mut s.rec_elapsed, &levels).show();
                ui.voice_note("vn", &levels, &mut s.note_playing, &mut s.note_progress, 40.0)
                    .author("Maya")
                    .speed(&mut s.note_speed)
                    .transcript("Deploy completed cleanly.")
                    .show();
                ui.voice_session("vs", &mut s.session_phase, &mut s.session_muted, 0.7)
                    .model("lumen-voice")
                    .caption("Ready to listen.")
                    .show();
            });
        })
    };

    let mut out = step(&mut ui, &mut s, vec![]);
    for _ in 0..40 {
        out = step(&mut ui, &mut s, vec![]);
    }
    assert!(out.repaint_after.is_none(), "idle voice widgets must have zero wakeups");

    let tree = out.a11y.as_ref().unwrap();
    assert!(tree.problems().is_empty(), "voice widgets a11y problems: {:?}\n{}", tree.problems(), tree.dump());

    // Drive voice recorder via screen reader: Record -> Pause.
    let rec_btn = tree.find(Role::Button, "Record").unwrap().id;
    let _ = step(&mut ui, &mut s, vec![Event::A11y { target: Id(rec_btn), action: A11yAction::Click }]);
    assert_eq!(s.rec_state, VoiceRecorderState::Recording);
    let out = step(&mut ui, &mut s, vec![]);
    let pause_btn = out.a11y.as_ref().unwrap().find(Role::Button, "Pause").unwrap().id;
    let _ = step(&mut ui, &mut s, vec![Event::A11y { target: Id(pause_btn), action: A11yAction::Click }]);
    assert_eq!(s.rec_state, VoiceRecorderState::Paused);

    // Drive voice note scrubber & speed toggle via screen reader.
    let out = step(&mut ui, &mut s, vec![]);
    let scrub_id = out.a11y.as_ref().unwrap().find(Role::Slider, "Voice note playback position").unwrap().id;
    let speed_id = out.a11y.as_ref().unwrap().find(Role::Button, "Playback speed 1×").unwrap().id;
    let _ = step(
        &mut ui,
        &mut s,
        vec![
            Event::A11y { target: Id(scrub_id), action: A11yAction::Increment },
            Event::A11y { target: Id(speed_id), action: A11yAction::Click },
        ],
    );
    assert!((s.note_progress - 0.30).abs() < 0.02, "expected ~0.30, got {}", s.note_progress);
    assert!((s.note_speed - 1.5).abs() < 0.01, "expected 1.5x, got {}", s.note_speed);

    // Drive voice session Start & Mute via screen reader.
    let out = step(&mut ui, &mut s, vec![]);
    let start_id = out.a11y.as_ref().unwrap().find(Role::Button, "Start").unwrap().id;
    let mute_id = out.a11y.as_ref().unwrap().find(Role::Button, "Mute").unwrap().id;
    let _ = step(
        &mut ui,
        &mut s,
        vec![
            Event::A11y { target: Id(start_id), action: A11yAction::Click },
            Event::A11y { target: Id(mute_id), action: A11yAction::Click },
        ],
    );
    assert_eq!(s.session_phase, VoiceSessionPhase::Listening);
    assert!(s.session_muted);
}

#[test]
fn coverage_smoke_for_remaining_ui_widgets() {
    let mut ui = Ui::new();
    ui.set_accessibility(true);
    let mut t = 0.0;
    let screen = vec2(960.0, 960.0);

    let mut date = Date::new(2026, 11, 20);
    let mut date_range = Some((Date::new(2026, 11, 10), Date::new(2026, 11, 18)));
    let mut color = Color::hex(0x0E6EE6);
    let mut step_val = 2i64;
    let mut toggle_val = 0u8;
    let mut radio_val = 0u8;
    let mut nav_active = 0usize;
    let mut bold_on = false;
    let mut ctx_open = false;

    let labels = ["Mon", "Tue", "Wed", "Thu"];
    let series = vec![Series::new("RPS", vec![12.0, 18.0, 15.0, 24.0])];
    let donut_parts = [("API", 45.0), ("Web", 35.0), ("Jobs", 20.0)];

    for frame in 0..3 {
        let out = run_frames(&mut ui, screen, &mut t, vec![], |ui| {
            ui.row().fill_width().gap(12.0).show(|ui| {
                ui.sidebar().show(|ui| {
                    ui.nav_header("L", "Lumen");
                    ui.nav_section("Main");
                    if ui.nav_item("home", "Home").selected(nav_active == 0).clicked() {
                        nav_active = 0;
                    }
                    ui.nav_footer(|ui| {
                        ui.label("Footer").small();
                    });
                });

                ui.column().fill_width().gap(10.0).show(|ui| {
                    ui.toolbar("tb", |tb| {
                        tb.toggle("bold", "Bold", &mut bold_on);
                    });
                    ui.card().pad(10.0).show(|ui| {
                        ui.settings(|s| {
                            s.row("Radio", "Pick one", |ui| {
                                ui.radio(&mut radio_val, 0, "Alpha");
                            });
                        });
                    });
                    ui.split_button("Deploy").show(|ui| {
                        ui.menu_label("Targets");
                        ui.menu_item("rocket", "Staging").show();
                        ui.menu_separator();
                        ui.menu_item("globe", "Production").show();
                    });
                    ui.copy_button("Copy", "cargo test");
                    ui.dropzone("dz", "Drop files").show();
                    ui.meter("Disk", 100.0, &[("Logs", 35.0), ("Cache", 30.0)]).show();
                    ui.stepper("st", &mut step_val, 0, 10);
                    ui.toggle_group("tg", &mut toggle_val, &[(0, "B"), (1, "I"), (2, "U")]);
                    ui.avatar("AL", 0, 28.0, None);
                    ui.avatar_group(&["AL", "BK", "CM"], 3, 24.0);
                    ui.skeleton(120.0, 14.0).show();
                    ui.empty_state("inbox", "All clear").description("Nothing queued.").show();
                    ui.kbd("⌘K");
                    ui.keycap("Enter").show();
                    ui.shortcut_keys(&["⌘", "Shift", "P"]);
                    ui.path_bar("pb", &["lumen", "crates"]);
                    ui.accent_picker();
                    ui.progress(Some(0.5));
                    ui.spinner(16.0);

                    ui.chart("ch", ChartKind::Line, &labels, series.clone()).show();
                    ui.area_chart("ac", &labels, series.clone()).show();
                    ui.bar_chart("bc", &labels, series.clone()).show();
                    ui.sparkline("sp", &[1.0, 3.0, 2.0, 5.0], None);
                    ui.sparkline_sized("sps", &[1.0, 3.0, 2.0, 5.0], None, Some(80.0));
                    ui.donut("dn", &donut_parts);
                    ui.donut_sized("dns", &donut_parts, 96.0);
                    ui.gauge("CPU", 0.42, "42%");
                    let warn_c = ui.color(Token::Warning);
                    ui.gauge_colored("Mem", 0.72, "72%", warn_c);
                    ui.stat("Uptime", "99.98%", Some(0.02), Some(&[99.9, 99.95, 99.98]));

                    ui.calendar(&mut date);
                    ui.calendar_range(&mut date_range);
                    ui.date_picker("Start date", &mut date);
                    ui.color_editor("ce", &mut color, true);

                    let trig = ui.button("Ctx").show();
                    let _ = ui.is_popover_open(trig.id);
                    if frame == 1 && !ctx_open {
                        ctx_open = true;
                        ui.open_context_menu(trig.id, vec2(100.0, 100.0));
                        ui.toast(Toast::new("Saved").success());
                    }
                    ui.swipe_row_reveal("sw_demo", None);
                    ui.status_bar(|sb| {
                        sb.item("check", "Ready");
                    });
                });
            });
        });
        assert!(out.draw.vertices.len() > 100);
    }
}

#[test]
fn chart_keyboard_scrub_gantt_drag_and_node_editor_nudge() {
    let mut ui = Ui::new();
    ui.set_accessibility(true);
    let mut t = 0.0;
    let screen = vec2(720.0, 720.0);

    let labels = ["Jan", "Feb", "Mar", "Apr"];
    let series = vec![Series::new("Revenue", vec![10.0, 25.0, 40.0, 30.0])];
    let weeks = ["W1", "W2", "W3", "W4"];
    let mut tasks = vec![GanttTask::new("Pipeline", 0.5, 1.5, 0.6)];
    let mut nodes = vec![
        GraphNode::new("Input", vec2(40.0, 40.0), &[], &["out"], Tone::Accent),
        GraphNode::new("Output", vec2(260.0, 60.0), &["in"], &[], Tone::Success),
    ];
    let wires = [GraphWire::new(0, 0, 1, 0)];

    // 1. Chart keyboard scrubbing updates a11y value readout cleanly.
    let _ = run_frames(&mut ui, screen, &mut t, vec![], |ui| {
        ui.line_chart("rev", &labels, series.clone()).height(180.0).show();
    });
    let out = run_frames(&mut ui, screen, &mut t, vec![], |ui| {
        ui.line_chart("rev", &labels, series.clone()).height(180.0).show();
    });
    let chart_id = out.a11y.as_ref().unwrap().find(Role::Image, "Line chart: Revenue").unwrap().id;
    let _ = run_frames(
        &mut ui,
        screen,
        &mut t,
        vec![Event::A11y { target: Id(chart_id), action: A11yAction::Focus }],
        |ui| {
            ui.line_chart("rev", &labels, series.clone()).height(180.0).show();
        },
    );
    let out = run_frames(
        &mut ui,
        screen,
        &mut t,
        vec![
            Event::Key { key: Key::ArrowRight, pressed: true, repeat: false, modifiers: Modifiers::default() },
            Event::Key { key: Key::ArrowRight, pressed: true, repeat: false, modifiers: Modifiers::default() },
        ],
        |ui| {
            ui.line_chart("rev", &labels, series.clone()).height(180.0).show();
        },
    );
    let val = out.a11y.as_ref().unwrap().find(Role::Image, "Line chart: Revenue").unwrap().info.value.clone().unwrap();
    assert!(val.contains("Feb") && val.contains("25"), "expected Feb: Revenue 25, got {val:?}");

    // 2. Gantt interactive bar drag moves start forward.
    let mut gantt_ui = Ui::new();
    let mut gt = 0.0;
    for _ in 0..2 {
        run_frames(&mut gantt_ui, vec2(600.0, 300.0), &mut gt, vec![], |ui| {
            ui.gantt_chart_interactive("g", &weeks, &mut tasks);
        });
    }
    // left_w = 224.0, tl_x0 = 224.0, tl_w = 364.0, col_w = 91.0 -> task at 0.5..2.0 spans x=269.5..406.0, cy=30+2+17=49
    let bar_mid = vec2(335.0, 49.0);
    let bar_drag = vec2(426.0, 49.0); // +91px = +1.0 col
    run_frames(
        &mut gantt_ui,
        vec2(600.0, 300.0),
        &mut gt,
        vec![
            Event::PointerMoved(bar_mid),
            Event::PointerButton { pos: bar_mid, button: PointerButton::Primary, pressed: true },
        ],
        |ui| {
            ui.gantt_chart_interactive("g", &weeks, &mut tasks);
        },
    );
    run_frames(&mut gantt_ui, vec2(600.0, 300.0), &mut gt, vec![Event::PointerMoved(bar_drag)], |ui| {
        ui.gantt_chart_interactive("g", &weeks, &mut tasks);
    });
    run_frames(
        &mut gantt_ui,
        vec2(600.0, 300.0),
        &mut gt,
        vec![Event::PointerButton { pos: bar_drag, button: PointerButton::Primary, pressed: false }],
        |ui| {
            ui.gantt_chart_interactive("g", &weeks, &mut tasks);
        },
    );
    assert!((tasks[0].start - 1.5).abs() < 0.05, "expected gantt start ~1.5 after drag, got {}", tasks[0].start);

    // 3. NodeEditor keyboard nudge moves selected node cleanly.
    let mut n_ui = Ui::new();
    n_ui.set_accessibility(true);
    let mut nt = 0.0;
    let _ = run_frames(&mut n_ui, vec2(600.0, 320.0), &mut nt, vec![], |ui| {
        ui.node_editor("ne", &mut nodes, &wires, 240.0);
    });
    let n_out = run_frames(&mut n_ui, vec2(600.0, 320.0), &mut nt, vec![], |ui| {
        ui.node_editor("ne", &mut nodes, &wires, 240.0);
    });
    let ne_id = n_out.a11y.as_ref().unwrap().find(Role::Group, "Node graph, 2 nodes").unwrap().id;
    let _ = run_frames(
        &mut n_ui,
        vec2(600.0, 320.0),
        &mut nt,
        vec![Event::A11y { target: Id(ne_id), action: A11yAction::Focus }],
        |ui| {
            ui.node_editor("ne", &mut nodes, &wires, 240.0);
        },
    );
    let _ = run_frames(
        &mut n_ui,
        vec2(600.0, 320.0),
        &mut nt,
        vec![Event::Key { key: Key::ArrowRight, pressed: true, repeat: false, modifiers: Modifiers::default() }],
        |ui| {
            ui.node_editor("ne", &mut nodes, &wires, 240.0);
        },
    );
    assert!((nodes[0].pos.x - 48.0).abs() < 0.01, "expected node 0 nudged +8px to 48.0, got {}", nodes[0].pos.x);
}

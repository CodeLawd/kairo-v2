//! UI integration tests for the shell: navigation, shortcuts, quit paths,
//! imports, overlays, the interface scale, What's New and feedback.

use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, Focusable, Global, SharedString, TestAppContext,
    Window, WindowBounds, WindowOptions, px, size,
};
use kairo_domain::import_menu::ImportKind;
use kairo_domain::settings::{ShortcutBindings, ShortcutCommand};
use ui_shell::keymap::{
    About, ActualSize, Import, ImportKindValue, Quit, SongSearch, ToggleScreens, WorkspaceCommand,
    ZoomIn, ZoomOut,
};
use ui_shell::state::{AccountView, UpdateState};
use ui_shell::{Overlay, Route, Shell, ShellOptions, ShellRequest, ShellState};

#[derive(Default)]
struct Seen {
    requests: Vec<ShellRequest>,
    commands: Vec<ShortcutCommand>,
}
impl Global for Seen {}

fn setup(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kairo_ui_kit::init(kairo_ui_kit::Appearance::Dark, cx);
        ui_shell::keymap::bind(cx);
        cx.set_global(Seen::default());
        // A workspace that takes commands (prompt 076 builds the real ones).
        cx.on_action(|action: &WorkspaceCommand, cx| {
            cx.global_mut::<Seen>().commands.push(action.0.0)
        });
    });
}

fn open(cx: &mut TestAppContext, version: &str) -> (AnyWindowHandle, Entity<Shell>) {
    open_sized(cx, version, 800.)
}

fn open_sized(
    cx: &mut TestAppContext,
    version: &str,
    height: f32,
) -> (AnyWindowHandle, Entity<Shell>) {
    let options = ShellOptions {
        version: version.into(),
        dev: false,
        user_data: None,
        splash: false,
    };
    let (handle, shell) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1280.), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            move |window, cx| cx.new(|cx| Shell::new(options, window, cx)),
        )
        .expect("open shell")
    });
    cx.update(|cx| {
        cx.subscribe(&shell, |_, request: &ShellRequest, cx| {
            cx.global_mut::<Seen>().requests.push(request.clone())
        })
        .detach();
    });
    (handle, shell)
}

fn ready(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |s, cx| s.mark_ready(window, cx));
        shell.read(cx).focus_handle(cx).focus(window, cx);
        window.render_frame(cx);
        kairo_ui_kit::a11y_audit::check(window);
    })
    .unwrap();
}

fn requests(cx: &mut TestAppContext) -> Vec<ShellRequest> {
    cx.update(|cx| cx.global::<Seen>().requests.clone())
}

fn dispatch(cx: &mut TestAppContext, handle: AnyWindowHandle, action: impl gpui_kit::Action) {
    cx.update_window(handle, |_, window: &mut Window, cx| {
        window.dispatch_action(Box::new(action), cx);
        window.render_frame(cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_rail_navigates_every_workspace(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("app-workspace").label(), Some("Operator"));
        for w in ui_shell::WORKSPACES.iter() {
            window.click(SharedString::from(format!("rail-{}", w.route.as_str())), cx);
            window.render_frame(cx);
            assert_eq!(window.find("app-workspace").label(), Some(w.label));
            assert_eq!(shell.read(cx).route(), w.route);
            assert_eq!(
                window
                    .find(SharedString::from(format!("rail-{}", w.route.as_str())))
                    .selected(),
                Some(true)
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn rail_labels_always_stay_visible(cx: &mut TestAppContext) {
    setup(cx);
    for height in [600., 900.] {
        let (handle, shell) = open_sized(cx, "1.0.0", height);
        ready(cx, handle, &shell);
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.update_window(handle, |_, window, _| {
            let operator = window.find("rail-operator").bounds();
            assert!(operator.size.height > px(36.), "{height}: label hidden");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn imports_wait_for_the_ui_then_open_their_workspace(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    cx.update_window(handle, |_, window, cx| {
        shell.read(cx).focus_handle(cx).focus(window, cx)
    })
    .unwrap();
    dispatch(cx, handle, Import(ImportKindValue(ImportKind::Sermon)));
    assert!(
        requests(cx)
            .iter()
            .all(|r| !matches!(r, ShellRequest::Import(_))),
        "held until ready"
    );
    ready(cx, handle, &shell);
    assert!(requests(cx).contains(&ShellRequest::Import(ImportKind::Sermon)));
    cx.update(|cx| assert_eq!(shell.read(cx).route(), Route::Scripture));
    // A .kairo import has no route: the workspace stays.
    dispatch(cx, handle, Import(ImportKindValue(ImportKind::Kairo)));
    cx.update(|cx| assert_eq!(shell.read(cx).route(), Route::Scripture));
    assert_eq!(
        requests(cx).last(),
        Some(&ShellRequest::Import(ImportKind::Kairo))
    );
}

#[gpui_kit::test]
fn menu_commands_reach_the_shell_when_nothing_is_focused(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    // As after launch, or once a focused dialog closes.
    cx.update_window(handle, |_, window, cx| {
        window.blur(cx);
        window.render_frame(cx);
    })
    .unwrap();
    dispatch(
        cx,
        handle,
        Import(ImportKindValue(ImportKind::ProPresenter)),
    );
    assert_eq!(
        requests(cx).last(),
        Some(&ShellRequest::Import(ImportKind::ProPresenter))
    );
}

#[gpui_kit::test]
fn about_asks_for_the_about_panel_not_whats_new(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        shell.read(cx).focus_handle(cx).focus(window, cx)
    })
    .unwrap();
    dispatch(cx, handle, About);
    if cfg!(target_os = "macos") {
        assert_eq!(requests(cx).last(), Some(&ShellRequest::ShowAbout));
    }
}

#[gpui_kit::test]
fn kairo_files_are_delivered_once_ready(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    let file = std::path::PathBuf::from("/tmp/service.kairo");
    cx.update(|cx| shell.update(cx, |s, cx| s.open_kairo_files(vec![file.clone()], cx)));
    assert!(requests(cx).is_empty());
    ready(cx, handle, &shell);
    assert_eq!(requests(cx), vec![ShellRequest::OpenKairoFiles(vec![file])]);
}

#[gpui_kit::test]
fn quitting_asks_once_and_cancel_allows_asking_again(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    dispatch(cx, handle, Quit);
    dispatch(cx, handle, Quit);
    cx.update_window(handle, |_, window, cx| {
        let dialogs = window.find_all_by_role(gpui_kit::Role::AlertDialog);
        assert_eq!(dialogs.len(), 1, "one prompt for repeated requests");
        assert_eq!(dialogs[0].label(), Some("Quit Kairo?"));
        window.click("keep-open", cx);
        window.render_frame(cx);
        assert!(
            window
                .find_all_by_role(gpui_kit::Role::AlertDialog)
                .is_empty()
        );
    })
    .unwrap();
    cx.update(|cx| assert!(!shell.read(cx).quit_open()));
    dispatch(cx, handle, Quit);
    cx.update(|cx| {
        assert!(
            shell.read(cx).quit_open(),
            "asked again after Keep Kairo open"
        )
    });
}

#[gpui_kit::test]
fn window_close_asks_and_confirming_lets_the_next_request_through(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    let allowed = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| s.request_quit(window, cx))
        })
        .unwrap();
    assert!(!allowed, "the first close only asks");
    cx.update(|cx| {
        shell.update(cx, |s, cx| s.respond_to_quit(true, cx));
        assert!(!shell.read(cx).quit_open());
    });
}

#[gpui_kit::test]
fn the_updater_install_skips_the_question(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update(|cx| shell.update(cx, |s, _| s.allow_quit()));
    let allowed = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| s.request_quit(window, cx))
        })
        .unwrap();
    assert!(allowed);
    cx.update(|cx| assert!(!shell.read(cx).quit_open()));
}

#[gpui_kit::test]
fn workspace_commands_follow_custom_bindings(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        window.press("space", cx);
        window.press("pagedown", cx);
    })
    .unwrap();
    cx.update(|cx| {
        assert_eq!(
            cx.global::<Seen>().commands,
            vec![ShortcutCommand::Approve, ShortcutCommand::Next]
        );
        cx.global_mut::<Seen>().commands.clear();
        let state = ShellState {
            shortcuts: ShortcutBindings {
                approve: Some(vec!["Mod+p".into()]),
                ..Default::default()
            },
            ..Default::default()
        };
        shell.update(cx, |s, cx| s.set_state(state, cx));
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("space", cx);
        window.press("secondary-p", cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(cx.global::<Seen>().commands, vec![ShortcutCommand::Approve]));
}

#[gpui_kit::test]
fn workspace_commands_never_fire_in_a_text_field(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update(|cx| {
        let state = ShellState {
            account: AccountView {
                signed_in: true,
                name: Some("Ada".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        shell.update(cx, |s, cx| s.set_state(state, cx));
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("account", cx);
        window.render_frame(cx);
        window.click("account-feedback", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let field = window.find_by_label("Your feedback");
        window.click(field.path().last().cloned().unwrap(), cx);
        window.input("Great", cx);
        window.press("space", cx);
        window.press("backspace", cx);
    })
    .unwrap();
    cx.update(|cx| {
        assert!(
            cx.global::<Seen>().commands.is_empty(),
            "{:?}",
            cx.global::<Seen>().commands
        )
    });
}

#[gpui_kit::test]
fn song_search_and_screens_shortcuts_open_and_escape_closes(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    dispatch(cx, handle, SongSearch);
    cx.update(|cx| assert_eq!(shell.read(cx).overlay(), Some(Overlay::SongSearch)));
    cx.update_window(handle, |_, window, cx| {
        window.press("escape", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(shell.read(cx).overlay(), None));
    dispatch(cx, handle, ToggleScreens);
    cx.update(|cx| assert_eq!(shell.read(cx).overlay(), Some(Overlay::Screens)));
    dispatch(cx, handle, ToggleScreens);
    cx.update(|cx| assert_eq!(shell.read(cx).overlay(), None));
    // ⌥⌘1 is bound.
    cx.update_window(handle, |_, window, cx| {
        window.press("alt-secondary-1", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(shell.read(cx).overlay(), Some(Overlay::Screens)));
}

#[gpui_kit::test]
fn zoom_steps_the_interface_scale(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    dispatch(cx, handle, ZoomIn);
    dispatch(cx, handle, ZoomIn);
    cx.update(|cx| {
        assert_eq!(shell.read(cx).scale().factor(), 1.25);
        use gpui_kit::component::ActiveTheme;
        assert_eq!(cx.theme().font_size, px(20.));
    });
    dispatch(cx, handle, ZoomOut);
    dispatch(cx, handle, ActualSize);
    cx.update(|cx| assert_eq!(shell.read(cx).scale().factor(), 1.0));
}

#[gpui_kit::test]
fn whats_new_shows_after_an_update_but_waits_out_a_live_service(cx: &mut TestAppContext) {
    setup(cx);
    let entries = ui_shell::whats_new::changelog();
    let (newest, older) = (entries[0].version.clone(), entries[1].version.clone());
    let (handle, shell) = open(cx, &newest);
    ready(cx, handle, &shell);
    cx.update(|cx| {
        let live = ShellState {
            transcribing: true,
            whats_new_last_seen: Some(older.clone().into()),
            ..Default::default()
        };
        shell.update(cx, |s, cx| s.set_state(live, cx));
        assert!(shell.read(cx).whats_new().is_none(), "waits while live");
        let calm = ShellState {
            whats_new_last_seen: Some(older.into()),
            ..Default::default()
        };
        shell.update(cx, |s, cx| s.set_state(calm, cx));
        assert_eq!(
            shell.read(cx).whats_new().map(|e| e.version.clone()),
            Some(newest.clone())
        );
    });
    assert!(requests(cx).contains(&ShellRequest::MarkWhatsNewSeen(newest.into())));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .find_all_by_role(gpui_kit::Role::Dialog)
                .iter()
                .any(|d| d.label() == Some("What's New in Kairo"))
        );
        window.press("enter", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert!(shell.read(cx).whats_new().is_none()));
}

#[gpui_kit::test]
fn a_fresh_install_records_the_version_without_a_sheet(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.33");
    ready(cx, handle, &shell);
    cx.update(|cx| {
        let state = ShellState {
            whats_new_last_seen: Some("".into()),
            ..Default::default()
        };
        shell.update(cx, |s, cx| s.set_state(state, cx));
        assert!(shell.read(cx).whats_new().is_none());
    });
    assert!(requests(cx).contains(&ShellRequest::MarkWhatsNewSeen("1.0.33".into())));
}

#[gpui_kit::test]
fn update_pill_takes_two_clicks_to_install(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        assert!(
            window.try_find("update-pill").is_none(),
            "nothing while idle"
        );
        shell.update(cx, |s, cx| {
            s.set_state(
                ShellState {
                    update: UpdateState::Downloaded {
                        version: "1.0.1".into(),
                    },
                    ..Default::default()
                },
                cx,
            )
        });
        window.render_frame(cx);
        window.click("update-pill", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert!(!requests(cx).contains(&ShellRequest::InstallUpdate));
    cx.update_window(handle, |_, window, cx| {
        window.click("update-pill", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert!(requests(cx).contains(&ShellRequest::InstallUpdate));
}

#[gpui_kit::test]
fn clear_asks_the_app_to_clear_live_output(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        window.click("clear", cx);
    })
    .unwrap();
    assert!(requests(cx).contains(&ShellRequest::ClearLive));
}

#[gpui_kit::test]
fn upgrade_notes_show_only_when_given_and_dismiss(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        assert!(window.try_find("migration-notes").is_none());
        shell.update(cx, |s, cx| {
            s.set_migration_notes(vec!["The media folder isn’t available.".into()], cx)
        });
        window.render_frame(cx);
        assert_eq!(
            window.find("migration-notes").label(),
            Some("Upgrade notes")
        );
        window.click("migration-notes-dismiss", cx);
        window.render_frame(cx);
        assert!(window.try_find("migration-notes").is_none());
        assert!(shell.read(cx).migration_notes().is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
fn audience_and_stage_toggles_switch_screen_groups(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update(|cx| {
        cx.global_mut::<Seen>().requests.clear();
        shell.update(cx, |s, cx| {
            s.set_state(
                ShellState {
                    audience_on: Some(true),
                    stage_on: Some(false),
                    ..Default::default()
                },
                cx,
            )
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("audience-screen", cx);
        window.click("stage-screen", cx);
    })
    .unwrap();
    cx.update(|cx| {
        assert_eq!(
            cx.global::<Seen>().requests,
            vec![
                ShellRequest::SetScreenGroupEnabled {
                    stage: false,
                    enabled: false,
                },
                ShellRequest::SetScreenGroupEnabled {
                    stage: true,
                    enabled: true,
                },
            ]
        );
    });
}

#[gpui_kit::test]
fn the_key_asks_twice_before_screens_go_dark_over_something_live(cx: &mut TestAppContext) {
    use ui_shell::keymap::ToggleAudienceScreens;
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    let set = |cx: &mut TestAppContext, on: bool, live: Option<&'static str>| {
        cx.update(|cx| {
            cx.global_mut::<Seen>().requests.clear();
            shell.update(cx, |s, cx| {
                s.set_state(
                    ShellState {
                        audience_on: Some(on),
                        live_label: live.map(Into::into),
                        ..Default::default()
                    },
                    cx,
                )
            })
        })
    };
    let off = ShellRequest::SetScreenGroupEnabled {
        stage: false,
        enabled: false,
    };

    // Nothing live: one press is enough.
    set(cx, true, None);
    dispatch(cx, handle, ToggleAudienceScreens);
    assert!(requests(cx).contains(&off));

    // Live: the first press only warns, the second turns them off.
    set(cx, true, Some("John 3:16"));
    dispatch(cx, handle, ToggleAudienceScreens);
    assert!(!requests(cx).contains(&off));
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("screens-off-armed").is_some());
    })
    .unwrap();
    dispatch(cx, handle, ToggleAudienceScreens);
    assert!(requests(cx).contains(&off));

    // The warning lapses, so a late press warns again.
    set(cx, true, Some("John 3:16"));
    dispatch(cx, handle, ToggleAudienceScreens);
    cx.executor()
        .advance_clock(ui_shell::shell::SCREENS_OFF_WINDOW);
    cx.run_until_parked();
    dispatch(cx, handle, ToggleAudienceScreens);
    assert!(!requests(cx).contains(&off));

    // Turning them on never asks.
    set(cx, false, Some("John 3:16"));
    dispatch(cx, handle, ToggleAudienceScreens);
    assert!(requests(cx).contains(&ShellRequest::SetScreenGroupEnabled {
        stage: false,
        enabled: true,
    }));
}

#[gpui_kit::test]
fn the_clear_keys_name_their_layer(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    let (one, all) = if cfg!(target_os = "macos") {
        ("ctrl-cmd-4", "ctrl-cmd-backspace")
    } else {
        ("ctrl-f4", "ctrl-shift-backspace")
    };
    cx.update_window(handle, |_, window, cx| {
        shell.read(cx).focus_handle(cx).focus(window, cx);
        window.render_frame(cx);
        window.press(one, cx);
        window.press(all, cx);
    })
    .unwrap();
    let seen = requests(cx);
    assert!(seen.contains(&ShellRequest::ClearLayer(3)));
    assert!(seen.contains(&ShellRequest::ClearAll));
}

struct ThemesBody;

impl gpui_kit::Render for ThemesBody {
    fn render(
        &mut self,
        _: &mut Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::base::TestSupportExt;
        use gpui_kit::{InteractiveElement, ParentElement, Styled};
        gpui_kit::div()
            .id("themes-body")
            .test_support()
            .w(px(200.))
            .h(px(100.))
            .child("Looks body")
    }
}

#[gpui_kit::test]
fn the_looks_button_opens_its_popover(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update(|cx| {
        let body = cx.new(|_| ThemesBody);
        shell.update(cx, |s, cx| {
            s.set_screen_themes(body.into(), std::rc::Rc::new(|_, _, _| {}), cx)
        });
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("screen-themes", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(shell.read(cx).screen_themes_open(), "state not open");
        assert!(window.try_find("themes-body").is_some(), "body not drawn");
    })
    .unwrap();
}

#[gpui_kit::test]
fn screens_is_as_wide_as_the_workspaces_above_it(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let screens = window.find("rail-screens").bounds();
        let operator = window.find("rail-operator").bounds();
        assert_eq!(screens.size.width, operator.size.width);
        assert_eq!(screens.origin.x, operator.origin.x);
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_rail_opens_screens_and_view_keys_switch_workspaces(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("rail-screens", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert_eq!(shell.read(cx).overlay(), Some(Overlay::Screens)));
    dispatch(
        cx,
        handle,
        ui_shell::keymap::OpenWorkspace(ui_shell::keymap::RouteValue(Route::Lyrics)),
    );
    cx.update(|cx| assert_eq!(shell.read(cx).route(), Route::Lyrics));
}

#[gpui_kit::test]
fn always_quit_stops_asking_except_while_recording(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    dispatch(cx, handle, Quit);
    cx.update_window(handle, |_, window, cx| {
        window.click("always-quit", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| assert!(!shell.read(cx).quit_open()));
    // The next request goes through without the question.
    let allowed = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| s.request_quit(window, cx))
        })
        .unwrap();
    assert!(allowed);
}

#[gpui_kit::test]
fn a_finished_exit_cannot_dismiss_a_new_overlay(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        let old = cx.new(|_| ThemesBody);
        let current = cx.new(|_| ThemesBody);
        let current_id = current.entity_id();
        shell.update(cx, |s, cx| {
            s.set_overlay_builder(
                Overlay::SongSearch,
                Box::new(move |_, _, _| current.clone().into()),
            );
            s.open_overlay(Overlay::SongSearch, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("themes-body").is_some());
        shell.update(cx, |s, cx| {
            s.overlay_did_close(old.entity_id(), cx);
            assert_eq!(s.overlay(), Some(Overlay::SongSearch));
            s.overlay_did_close(current_id, cx);
            assert_eq!(s.overlay(), None);
        });
        window.render_frame(cx);
        assert!(window.try_find("themes-body").is_none(), "no second fade");
    })
    .unwrap();
}

#[gpui_kit::test]
fn reduced_motion_unmounts_closed_overlays_immediately(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, shell) = open(cx, "1.0.0");
    ready(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        kairo_ui_kit::set_reduced_motion(true, cx);
        shell.update(cx, |s, cx| {
            s.set_overlay_builder(
                Overlay::Screens,
                Box::new(|_, _, cx| cx.new(|_| ThemesBody).into()),
            );
            s.open_overlay(Overlay::Screens, cx);
        });
        window.render_frame(cx);
        assert!(window.try_find("themes-body").is_some());
        shell.update(cx, |s, cx| s.close_overlay(cx));
        window.render_frame(cx);
        assert!(window.try_find("themes-body").is_none());
    })
    .unwrap();
}

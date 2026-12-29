use super::document::Kind;
use super::editor::Tool;
use eframe::egui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Commands,
    Jump(i32),
    Save,
    Export,
    Extract,
    Blank,
    Properties,
    ToolMode(Tool),
    Undo,
    Redo,
    Delete,
    Open,
    New,
    Reopen,
    Recent(usize),
    Close,
    Sidebar,
    FitPage,
    AutoZoom,
    Preset(u16),
    ToggleLayout,
    Facing,
    Cover,
    Fullscreen,
    Present,
    Night,
    FitWidth,
    ZoomIn,
    ZoomOut,
    Right,
    Left,
    Find,
    Select,
    Go,
    Back,
    Forward,
    SelectPage,
    Bookmark,
    Rename,
    Help,
    Styles,
    Settings,
    About,
    Signature,
    Pending,
}
use Action::*;

fn item(
    ui: &mut Ui,
    action: &mut Option<Action>,
    name: &str,
    shortcut: &str,
    id: Action,
    enabled: bool,
) {
    let hint = if id == Pending {
        "Placeholder"
    } else {
        shortcut
    };
    if ui
        .add_enabled(
            enabled && id != Pending,
            Button::new(name)
                .shortcut_text(hint)
                .min_size(vec2(225., 25.)),
        )
        .clicked()
    {
        *action = Some(id);
        ui.close();
    }
}

pub fn show(
    ui: &mut Ui,
    loaded: bool,
    sidebar: bool,
    bookmarked: bool,
    editor: &super::editor::Editor,
    single_page: bool,
    night: bool,
    history: &super::reading::History,
    spread: super::Spread,
    recent: &[std::path::PathBuf],
) -> Option<Action> {
    let mut action = None;
    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(34., 4.), pos2(230., 30.)))
            .layout(Layout::left_to_right(Align::Center)),
    );

    bar.spacing_mut().item_spacing.x = 1.;
    MenuBar::new().ui(&mut bar, |ui| {
        ui.spacing_mut().button_padding = vec2(8., 5.);
        ui.menu_button("File", |ui| {
            item(ui, &mut action, "Open PDF…", "Ctrl+O", Open, true);
            item(ui, &mut action, "New window", "Ctrl+N", New, true);
            item(
                ui,
                &mut action,
                "Reopen closed PDF",
                "Ctrl+Shift+T",
                Reopen,
                !recent.is_empty(),
            );
            if !recent.is_empty() {
                ui.menu_button("Open recent", |ui| {
                    ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                        for (n, path) in recent.iter().enumerate() {
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            if ui
                                .add(
                                    Button::new(name.as_ref())
                                        .truncate()
                                        .min_size(vec2(220., 25.)),
                                )
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                action = Some(Recent(n));
                                ui.close();
                            }
                        }
                    });
                });
            }
            ui.separator();
            item(
                ui,
                &mut action,
                "Save as…",
                "Ctrl+Shift+S",
                Save,
                loaded && !editor.busy(),
            );
            item(
                ui,
                &mut action,
                "Export page as PNG…",
                "Ctrl+Shift+E",
                Export,
                loaded && !editor.busy(),
            );
            item(
                ui,
                &mut action,
                "Extract pages to PDF…",
                "",
                Extract,
                loaded && !editor.busy(),
            );
            item(ui, &mut action, "Print…", "", Pending, false);
            item(
                ui,
                &mut action,
                "Document properties…",
                "Ctrl+D",
                Properties,
                loaded,
            );
            ui.separator();
            item(ui, &mut action, "Close window", "Ctrl+W", Close, true);
        });
        ui.menu_button("View", |ui| {
            item(ui, &mut action, "Full screen", "F11", Fullscreen, true);
            item(
                ui,
                &mut action,
                "Presentation",
                "Ctrl+L",
                Present,
                loaded && !editor.busy(),
            );
            ui.separator();
            item(
                ui,
                &mut action,
                "Back",
                "Alt+Left",
                Back,
                loaded && !history.back.is_empty(),
            );
            item(
                ui,
                &mut action,
                "Forward",
                "Alt+Right",
                Forward,
                loaded && !history.forward.is_empty(),
            );
            item(ui, &mut action, "Go to page…", "Ctrl+G", Go, loaded);
            item(
                ui,
                &mut action,
                if sidebar {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                "F9",
                Sidebar,
                loaded,
            );
            ui.separator();
            for (name, key, id) in [
                ("Zoom in", "Ctrl++", ZoomIn),
                ("Zoom out", "Ctrl+-", ZoomOut),
                ("Fit page", "Ctrl+0", FitPage),
                ("Fit width", "Ctrl+2", FitWidth),
            ] {
                item(ui, &mut action, name, key, id, loaded);
            }
            ui.menu_button("Zoom presets", |ui| {
                item(ui, &mut action, "Automatic", "", AutoZoom, loaded);
                for percent in [50, 70, 85, 100, 125, 150, 175, 200, 300, 400] {
                    if percent == 100 {
                        item(
                            ui,
                            &mut action,
                            "Actual size (100%)",
                            "Ctrl+Shift+1",
                            Preset(100),
                            loaded,
                        );
                    } else {
                        item(
                            ui,
                            &mut action,
                            &format!("{percent}%"),
                            "",
                            Preset(percent),
                            loaded,
                        );
                    }
                }
            });
            ui.separator();
            item(ui, &mut action, "Rotate right", "Ctrl+R", Right, loaded);
            item(ui, &mut action, "Rotate left", "Ctrl+Shift+R", Left, loaded);
            ui.separator();
            item(
                ui,
                &mut action,
                if single_page {
                    "Continuous scrolling"
                } else {
                    if spread == super::Spread::Single {
                        "Single page"
                    } else {
                        "One spread at a time"
                    }
                },
                "Ctrl+1",
                ToggleLayout,
                loaded,
            );
            item(
                ui,
                &mut action,
                if spread == super::Spread::Single {
                    "Facing pages"
                } else {
                    "One page across"
                },
                "Ctrl+3",
                Facing,
                loaded,
            );
            item(
                ui,
                &mut action,
                if spread == super::Spread::Cover {
                    "Pair first two pages"
                } else {
                    "Separate cover"
                },
                "Ctrl+4",
                Cover,
                loaded,
            );
            item(
                ui,
                &mut action,
                if night {
                    "Turn off night mode"
                } else {
                    "Night mode"
                },
                "Ctrl+I",
                Night,
                loaded,
            );
        });
        ui.menu_button("Tools", |ui| {
            item(
                ui,
                &mut action,
                if bookmarked {
                    "Remove bookmark"
                } else {
                    "Bookmark page"
                },
                "Ctrl+B",
                Bookmark,
                loaded,
            );
            ui.separator();
            item(ui, &mut action, "Find text…", "Ctrl+F", Find, loaded);
            item(ui, &mut action, "Select text", "Alt+V", Select, loaded);
            item(
                ui,
                &mut action,
                "Select page text",
                "Ctrl+A",
                SelectPage,
                loaded,
            );
            ui.separator();
            for (tool, key) in [
                (Tool::Read, "Esc"),
                (Tool::Inspect, ""),
                (Tool::Draw(Kind::Highlight), "Ctrl+H"),
                (Tool::Draw(Kind::Underline), "Ctrl+U"),
                (Tool::Draw(Kind::Strike), "Ctrl+Shift+X"),
                (Tool::Draw(Kind::Ink), "Ctrl+E"),
                (Tool::Draw(Kind::Note), "Ctrl+6"),
                (Tool::Erase, ""),
            ] {
                item(
                    ui,
                    &mut action,
                    tool.label(),
                    key,
                    ToolMode(tool),
                    loaded && !editor.busy(),
                );
            }
            item(ui, &mut action, "Annotation styles…", "", Styles, true);
            ui.separator();
            item(
                ui,
                &mut action,
                "Delete annotation",
                "Del",
                Delete,
                editor.deletable(),
            );
            item(ui, &mut action, "Undo", "Ctrl+Z", Undo, editor.can_undo());
            item(ui, &mut action, "Redo", "Ctrl+Y", Redo, editor.can_redo());
            ui.separator();
            item(
                ui,
                &mut action,
                "Text box",
                "Ctrl+7",
                ToolMode(Tool::Draw(Kind::Text)),
                loaded,
            );
            item(
                ui,
                &mut action,
                "Insert PNG picture…",
                "",
                ToolMode(Tool::Draw(Kind::Picture)),
                loaded && !editor.busy(),
            );
            item(
                ui,
                &mut action,
                "Signature…",
                "",
                Signature,
                loaded && !editor.busy(),
            );
            ui.separator();
            item(
                ui,
                &mut action,
                "Rename bookmark…",
                "F2",
                Rename,
                loaded && bookmarked,
            );
            item(
                ui,
                &mut action,
                "Insert blank page after current page",
                "",
                Blank,
                loaded && !editor.busy(),
            );
        });
        ui.menu_button("Help", |ui| {
            item(ui, &mut action, "Find a command…", "Ctrl+K", Commands, true);
            item(ui, &mut action, "Keyboard shortcuts", "F1", Help, true);
            item(ui, &mut action, "Settings…", "Ctrl+,", Settings, true);
            item(ui, &mut action, "About Rune", "", About, true);
        });
    });
    action.or_else(|| ui.input(|i| i.events.iter().find_map(|e| shortcut(e, loaded))))
}

// A quick chord may be pressed and released within a single frame.
fn shortcut(event: &Event, loaded: bool) -> Option<Action> {
    let Event::Key {
        key,
        modifiers,
        pressed: true,
        repeat,
        ..
    } = event
    else {
        return None;
    };
    if *repeat && !matches!(key, Key::Plus | Key::Equals | Key::Minus) {
        return None;
    }
    match key {
        Key::T if modifiers.ctrl && modifiers.shift => Some(Reopen),
        Key::O | Key::T if modifiers.ctrl => Some(Open),
        Key::K if modifiers.ctrl => Some(Commands),
        Key::Comma if modifiers.ctrl => Some(Settings),
        Key::N if loaded && modifiers.ctrl && modifiers.shift => Some(Go),
        Key::N if modifiers.ctrl => Some(New),
        Key::ArrowLeft if loaded && modifiers.alt => Some(Back),
        Key::ArrowRight if loaded && modifiers.alt => Some(Forward),
        Key::W | Key::F4 if modifiers.ctrl => Some(Close),
        Key::F1 => Some(Help),
        Key::F2 if loaded => Some(Rename),
        Key::F11 => Some(Fullscreen),
        Key::F9 if loaded => Some(Sidebar),
        Key::V if loaded && modifiers.alt => Some(Select),
        _ if !loaded || !modifiers.ctrl => None,
        Key::S => Some(Save),
        Key::D => Some(Properties),
        Key::L => Some(Present),
        Key::A => Some(SelectPage),
        Key::X if modifiers.shift => Some(ToolMode(Tool::Draw(Kind::Strike))),
        Key::Z if modifiers.shift => Some(Redo),
        Key::Z => Some(Undo),
        Key::Y => Some(Redo),
        Key::H => Some(ToolMode(Tool::Draw(Kind::Highlight))),
        Key::U => Some(ToolMode(Tool::Draw(Kind::Underline))),
        Key::E if modifiers.shift => Some(Export),
        Key::E => Some(ToolMode(Tool::Draw(Kind::Ink))),
        Key::Num7 => Some(ToolMode(Tool::Draw(Kind::Text))),
        Key::Num6 => Some(ToolMode(Tool::Draw(Kind::Note))),
        Key::F => Some(Find),
        Key::G => Some(Go),
        Key::B => Some(Bookmark),
        Key::R => Some(if modifiers.shift { Left } else { Right }),
        Key::Num0 => Some(FitPage),
        Key::Num1 if modifiers.shift => Some(Preset(100)),
        Key::Num1 => Some(ToggleLayout),
        Key::I => Some(Night),
        Key::Num2 => Some(FitWidth),
        Key::Num3 => Some(Facing),
        Key::Num4 => Some(Cover),
        Key::Plus | Key::Equals => Some(ZoomIn),
        Key::Minus => Some(ZoomOut),
        _ => None,
    }
}
#[test]
fn shortcuts() {
    for (key, cmd) in [
        (Key::O, Open),
        (Key::T, Open),
        (Key::N, New),
        (Key::W, Close),
    ] {
        let event = Event::Key {
            key,
            modifiers: Modifiers::CTRL,
            pressed: true,
            physical_key: None,
            repeat: false,
        };
        assert!(shortcut(&event, false) == Some(cmd));
        assert!(shortcut(&event, true) == Some(cmd));
    }
}

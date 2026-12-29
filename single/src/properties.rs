use super::*;
fn row(ui: &mut Ui, name: &str, value: &str) {
    ui.weak(name);
    ui.add(
        Label::new(if value.is_empty() { "—" } else { value })
            .wrap()
            .selectable(true),
    );
    ui.end_row();
}

impl Shell {
    pub(super) fn properties_dialog(&mut self, ctx: &Context) {
        if self.properties.is_none() && self.reader.idle() {
            self.reader.request(Job::Properties);
        }
        let mut close = false;
        Modal::new(Id::unique("document properties")).show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 56.).min(520.);
            ui.set_width(width);
            ui.heading("Document properties");
            ui.separator();
            ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.68)
                .show(ui, |ui| {
                    let path = self.path.as_ref().unwrap();
                    let [w, h] = self.sizes[self.page as usize];
                    Grid::new("info")
                        .num_columns(2)
                        .min_col_width(105.)
                        .max_col_width(width - 148.)
                        .spacing(vec2(12., 7.))
                        .show(ui, |ui| {
                            row(ui, "File", &path.to_string_lossy());
                            row(ui, "Pages", &self.count.to_string());
                            let mixed = self
                                .sizes
                                .iter()
                                .any(|[a, b]| (a - w).abs() > 0.5 || (b - h).abs() > 0.5);
                            row(
                                ui,
                                &format!("Page {}", self.page + 1),
                                &format!(
                                    "{w:.1} × {h:.1} pt   ·   {:.1} × {:.1} mm{}",
                                    w * 25.4 / 72.,
                                    h * 25.4 / 72.,
                                    if mixed { "   ·   Mixed sizes" } else { "" }
                                ),
                            );
                            if let Some(Ok(info)) = &self.properties {
                                for (name, value) in &info.details {
                                    row(ui, name, value);
                                }
                            }
                        });
                    match &self.properties {
                        None => {
                            ui.spinner();
                            ui.label("Reading metadata and fonts…");
                        }
                        Some(Err(e)) => {
                            ui.label(*e);
                        }
                        Some(Ok(info)) => {
                            if !info.signatures.is_empty() {
                                ui.separator();
                                ui.strong("Digital signatures");
                                ui.label("Reported by the PDF. Signatures are not verified.");
                                ui.weak("Up to 100 signatures shown.");
                                for (i, signature) in info.signatures.iter().enumerate() {
                                    ui.collapsing(format!("Signature {}", i + 1), |ui| {
                                        Grid::new(("signature", i))
                                            .max_col_width(width - 170.)
                                            .show(ui, |ui| {
                                                for (name, value) in signature {
                                                    row(ui, name, value);
                                                }
                                            });
                                    });
                                }
                            }
                            ui.separator();
                            ui.strong(format!("Fonts ({})", info.fonts.len()));
                            if self.count > 50 {
                                ui.weak("First 50 pages only.");
                            }
                            if info.incomplete {
                                ui.weak("Font scan incomplete.");
                            }
                            Grid::new("fonts")
                                .max_col_width((width - 30.) / 2.)
                                .show(ui, |ui| {
                                    for (name, value) in &info.fonts {
                                        row(ui, name, value);
                                    }
                                });
                        }
                    }
                });
            ui.separator();
            close = ui.button("Close").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
        });
        if close {
            self.dialog = None;
        }
    }
}

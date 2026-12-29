//! Opt-in smoke test of the installed executable, with no user state or window.
use super::*;
use eframe::App;
use std::{
    fs,
    time::{Duration, Instant},
};

fn settle(app: &mut Shell, ctx: &Context) -> Result<(), String> {
    let mut frame = eframe::Frame::_new_kittest();
    let start = Instant::now();
    loop {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 760.))),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        if let Some(e) = app.error {
            return Err(e.into());
        }
        if app.reader.idle()
            && !app.editor.busy()
            && app.count > 0
            && app.pages.get(&app.page).is_some_and(Option::is_some)
        {
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err("Reader timed out".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
pub fn check() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "RuneRS-check-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let path = root.join("sample.pdf");
    let copy = root.join("edited.pdf");
    let sample = include_bytes!("../fixtures/NoText.pdf");
    fs::write(&path, sample).map_err(|e| e.to_string())?;
    let ctx = Context::default();
    let mut app = Shell::new(ctx.clone(), None);
    app.path = Some(path.clone());
    settle(&mut app, &ctx)?;
    if app.count != 1 {
        return Err("Unexpected sample".into());
    }
    let size = app.sizes[0];
    app.insert_blank(0);
    settle(&mut app, &ctx)?;
    if app.sizes != [size, size] || app.page != 1 {
        return Err("Insert failed".into());
    }
    app.editor.queue_save(copy.clone());
    settle(&mut app, &ctx)?;
    if app.editor.dirty()
        || !copy.is_file()
        || fs::read(&path).map_err(|e| e.to_string())? != sample[..]
    {
        return Err("Save verification failed".into());
    }
    println!(
        "PASS: rendered sample, inserted page, verified new copy, source unchanged. {}",
        root.display()
    );
    Ok(())
}

use tauri::{image::Image, AppHandle, Emitter};
use varyai_backend::pixel_cat::{self, Expression};

#[tauri::command]
pub(crate) fn pixel_cat_state() -> Expression {
    pixel_cat::current()
}

// Each cell in the 17 x 13 grid occupies three pixels in the 54px template.
// macOS uses transparent eyes. Color trays use a white face on cobalt.
pub(crate) fn status_icon(expression: Expression, template: bool) -> tauri::Result<Image<'static>> {
    let (base, left, top, step) = if template {
        (crate::tray::menu_bar_icon()?, 2, 26, 3)
    } else {
        (
            Image::from_bytes(include_bytes!("../../src/assets/icons/nav-icon.png"))?,
            8,
            14,
            1,
        )
    };
    let key = match expression {
        Expression::Working | Expression::Normal => return Ok(base),
        Expression::Happy => "happy",
        Expression::Idle => "idle",
        Expression::Blocked => "blocked",
        Expression::Exhausted => "exhausted",
    };
    let width = base.width() as usize;
    let mut pixels = base.rgba().to_vec();
    let faces: std::collections::HashMap<String, [String; 5]> =
        serde_json::from_str(include_str!("../../src/assets/icons/pixel-cat.json"))?;
    if let Some(rows) = faces.get(key) {
        for (y, row) in rows.iter().enumerate() {
            for (x, cell) in row.bytes().take(17).enumerate() {
                let color = match (template, cell == b'#') {
                    (true, true) => [0; 4],
                    (true, false) => [0, 0, 0, 255],
                    (false, true) => [12, 74, 217, 255],
                    (false, false) => [255; 4],
                };
                for dy in 0..step {
                    let offset = ((top + y * step + dy) * width + left + x * step) * 4;
                    for pixel in pixels[offset..offset + step * 4].chunks_exact_mut(4) {
                        pixel.copy_from_slice(&color);
                    }
                }
            }
        }
    }
    Ok(Image::new_owned(pixels, base.width(), base.height()))
}

fn update_icon(app: &AppHandle, expression: Expression) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id(crate::tray::TRAY_ID) else {
        return Ok(());
    };
    let image = status_icon(expression, cfg!(target_os = "macos"))?;
    #[cfg(target_os = "macos")]
    {
        let icon = image.try_into()?;
        tray.with_inner_tray_icon(move |inner| inner.set_icon_with_as_template(Some(icon), true))??;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    tray.set_icon(Some(image))
}

pub(crate) fn start(app: AppHandle) {
    let mut last_icon = None;
    tauri::async_runtime::spawn(pixel_cat::observe(move |expression| {
        let _ = app.emit("pixel-cat-state", expression);
        let icon = if expression == Expression::Working {
            Expression::Normal
        } else {
            expression
        };
        if last_icon != Some(icon) {
            match update_icon(&app, icon) {
                Ok(()) => last_icon = Some(icon),
                Err(error) => log::warn!("Unable to refresh status icon: {error}"),
            }
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use Expression::*;

    #[test]
    fn all_faces_share_the_template_and_have_distinct_readable_cutouts() {
        let template = crate::tray::menu_bar_icon().unwrap();
        let mut faces = std::collections::HashSet::new();
        let mut colors = std::collections::HashSet::new();
        for expression in [Normal, Happy, Idle, Blocked, Exhausted] {
            let icon = status_icon(expression, true).unwrap();
            assert!(faces.insert(icon.rgba().to_vec()));
            if expression == Normal {
                assert_eq!(icon.rgba(), template.rgba());
            }
            let color = status_icon(expression, false).unwrap();
            assert_eq!((color.width(), color.height()), (32, 32));
            assert!(colors.insert(color.rgba().to_vec()));
            assert_eq!(color.rgba()[3], 0);
            for (i, pixel) in icon.rgba().chunks_exact(4).enumerate() {
                assert_eq!(&pixel[..3], &[0, 0, 0]);
                let x = i % 54;
                let y = i / 54;
                if !(26..41).contains(&y) || !(2..53).contains(&x) {
                    assert_eq!(pixel[3], template.rgba()[i * 4 + 3]);
                }
            }
        }
    }
}

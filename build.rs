//! Build script: renders the SendForge icon (vector, via tiny-skia) into a
//! multi-size .ico and a PNG for the window, then embeds the icon, manifest and version info.

#![allow(clippy::field_reassign_with_default)]

use std::{env, fs, path::PathBuf};
use tiny_skia::*;

fn rounded_rect(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.quad_to(x1, y0, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.quad_to(x1, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.quad_to(x0, y1, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.quad_to(x0, y0, x0 + r, y0);
    pb.close();
    pb.finish().expect("rounded rect")
}

fn gradient(from: (f32, f32), to: (f32, f32), stops: &[(f32, [u8; 4])]) -> Shader<'static> {
    LinearGradient::new(
        Point::from_xy(from.0, from.1),
        Point::from_xy(to.0, to.1),
        stops
            .iter()
            .map(|(at, c)| GradientStop::new(*at, Color::from_rgba8(c[0], c[1], c[2], c[3])))
            .collect(),
        SpreadMode::Pad,
        Transform::identity(),
    )
    .expect("gradient")
}

/// A phone with a code to scan, and a file that flies out of it.
fn render_icon(size: u32) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).expect("pixmap");
    let s = size as f32 / 256.0;
    let id = Transform::identity();
    let small = size < 40;
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let fill = |pm: &mut Pixmap, paint: &Paint, r: [f32; 4], round: f32| {
        let p = rounded_rect(r[0] * s, r[1] * s, r[2] * s, r[3] * s, round * s);
        pm.fill_path(&p, paint, FillRule::Winding, id, None);
    };

    // Background: rounded square, green -> violet.
    paint.shader = gradient(
        (8.0 * s, 8.0 * s),
        (248.0 * s, 248.0 * s),
        &[
            (0.0, [0x18, 0xd0, 0x8c, 255]),
            (0.5, [0x1b, 0x8f, 0xd8, 255]),
            (1.0, [0x5a, 0x2b, 0xd6, 255]),
        ],
    );
    fill(&mut pm, &paint, [8.0, 8.0, 248.0, 248.0], 56.0);

    // The phone.
    paint.shader = Shader::SolidColor(Color::WHITE);
    fill(&mut pm, &paint, [40.0, 34.0, 154.0, 222.0], 24.0);
    // Corners of a code on its screen.
    let ink = Color::from_rgba8(0x1c, 0x1f, 0x4a, 255);
    if small {
        for (x, y) in [(58.0, 62.0), (104.0, 62.0), (58.0, 108.0)] {
            paint.shader = Shader::SolidColor(ink);
            fill(&mut pm, &paint, [x, y, x + 32.0, y + 32.0], 4.0);
        }
    } else {
        for (x, y) in [(56.0, 60.0), (102.0, 60.0), (56.0, 106.0)] {
            for (inset, white) in [(0.0, false), (7.0, true), (13.0, false)] {
                paint.shader = Shader::SolidColor(if white { Color::WHITE } else { ink });
                let r = [x + inset, y + inset, x + 36.0 - inset, y + 36.0 - inset];
                fill(&mut pm, &paint, r, 6.0 - inset / 3.0);
            }
        }
        paint.shader = Shader::SolidColor(ink);
        fill(&mut pm, &paint, [80.0, 202.0, 114.0, 209.0], 3.5);
    }

    // The arrow leaves the phone; a dark edge keeps it apart from it.
    let mut pb = PathBuilder::new();
    let points = [
        (96.0, 146.0),
        (166.0, 146.0),
        (166.0, 112.0),
        (232.0, 166.0),
        (166.0, 220.0),
        (166.0, 186.0),
        (96.0, 186.0),
    ];
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            pb.move_to(x * s, y * s);
        } else {
            pb.line_to(x * s, y * s);
        }
    }
    pb.close();
    let arrow = pb.finish().expect("arrow");
    let mut stroke = Stroke::default();
    stroke.line_join = LineJoin::Round;
    stroke.width = 26.0 * s;
    paint.shader = Shader::SolidColor(Color::from_rgba8(0x2b, 0x4f, 0xc4, 255));
    pm.stroke_path(&arrow, &paint, &stroke, id, None);
    paint.shader = gradient(
        (96.0 * s, 112.0 * s),
        (232.0 * s, 220.0 * s),
        &[(0.0, [0xff, 0xe0, 0x5c, 255]), (1.0, [0xff, 0xa6, 0x2b, 255])],
    );
    stroke.width = 10.0 * s;
    pm.stroke_path(&arrow, &paint, &stroke, id, None);
    pm.fill_path(&arrow, &paint, FillRule::Winding, id, None);
    pm.encode_png().expect("png")
}

fn write_ico(path: &PathBuf, sizes: &[u32]) {
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| render_icon(s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (i, &s) in sizes.iter().enumerate() {
        let b = if s >= 256 { 0 } else { s as u8 };
        out.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(pngs[i].len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += pngs[i].len() as u32;
    }
    for p in &pngs {
        out.extend_from_slice(p);
    }
    fs::write(path, out).expect("write ico");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("sendforge.ico");
    write_ico(&ico, &[16, 20, 24, 32, 40, 48, 64, 256]);
    let png = render_icon(256);
    fs::write(out.join("icon-256.png"), &png).expect("write png");
    // Everything above goes to OUT_DIR only. The committed docs/assets/sendforge-icon.png
    // is refreshed only on request: FORGE_WRITE_DOCS_ICON=1 cargo build
    println!("cargo:rerun-if-env-changed=FORGE_WRITE_DOCS_ICON");
    if env::var_os("FORGE_WRITE_DOCS_ICON").is_some() {
        let docs_png = PathBuf::from("docs/assets/sendforge-icon.png");
        if fs::read(&docs_png).ok().as_deref() != Some(&png[..]) {
            let _ = fs::create_dir_all("docs/assets");
            let _ = fs::write(&docs_png, &png);
        }
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ver = env::var("CARGO_PKG_VERSION").expect("version");
    let parts: Vec<u16> = ver.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (ma, mi, pa) = (
        parts[0],
        parts.get(1).copied().unwrap_or(0),
        parts.get(2).copied().unwrap_or(0),
    );
    let ver4 = format!("{ma}.{mi}.{pa}.0");
    println!("cargo:rerun-if-changed=res/sendforge.manifest.in");
    let manifest = fs::read_to_string("res/sendforge.manifest.in")
        .expect("manifest")
        .replace("@VERSION4@", &ver4);
    let manifest_path = out.join("sendforge.manifest");
    fs::write(&manifest_path, manifest).expect("write manifest");
    let esc = |p: &PathBuf| p.display().to_string().replace('\\', "\\\\");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{ico}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {ma},{mi},{pa},0
PRODUCTVERSION {ma},{mi},{pa},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Zheer Khalid (zheer.dev)"
      VALUE "FileDescription", "SendForge phone and PC file transfer"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "SendForge"
      VALUE "LegalCopyright", "Copyright (c) 2026 Zheer Khalid. MIT License."
      VALUE "OriginalFilename", "SendForge.exe"
      VALUE "ProductName", "SendForge"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        ico = esc(&ico),
        manifest = esc(&manifest_path),
    );
    let rc_path = out.join("sendforge.rc");
    fs::write(&rc_path, rc).expect("write rc");
    embed_resource::compile(&rc_path, embed_resource::NONE);
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
}

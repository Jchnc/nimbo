//! Development tasks, run as `cargo xtask <task>`:
//!
//! - `icons`: renders `assets/brand/nimbo.svg` into the Windows icon
//!   (`nimbo.ico`, every size Explorer and the taskbar ask for) and PNGs for
//!   the README and Linux desktop files.
//! - `installer-art`: renders the installer bitmaps and turns `LICENSE` into
//!   the RTF the installer shows.
//! - `msi`: builds the release binary and packs it into the Windows installer
//!   with WiX Toolset 5 (`dotnet tool install --global wix --version 5.0.2`
//!   and `wix extension add -g WixToolset.UI.wixext/5.0.2`), plus its SHA-256.

mod raster;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

/// Sizes packed into the `.ico`: small icons, list views, the taskbar at
/// every scale factor and the large Explorer views.
const ICO_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
/// Standalone PNG renders.
const PNG_SIZES: [u32; 2] = [256, 512];
/// WiX packages the installer needs, pinned with the toolset.
const WIX_UI_EXTENSION: &str = "WixToolset.UI.wixext";
const INSTALLER_CULTURE: &str = "es-ES";
const INSTALLER_LOCALIZATION: &str = "es-es.wxl";

fn main() -> Result<()> {
    let root = workspace_root()?;
    match env::args().nth(1).as_deref() {
        Some("icons") => icons(&root),
        Some("installer-art") => installer_art(&root),
        Some("msi") => msi(&root),
        _ => bail!("usage: cargo xtask <icons | installer-art | msi>"),
    }
}

fn workspace_root() -> Result<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .map(Path::to_path_buf)
        .context("xtask lives inside the workspace")
}

fn icons(root: &Path) -> Result<()> {
    let brand = root.join("assets/brand");
    let tree = raster::load(&brand.join("nimbo.svg"))?;

    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in ICO_SIZES {
        let pixmap = raster::render(&tree, size, size)?;
        let image = ico::IconImage::from_rgba_data(size, size, raster::straight_rgba(&pixmap));
        icon_dir.add_entry(ico::IconDirEntry::encode(&image)?);
    }
    let ico_path = brand.join("nimbo.ico");
    icon_dir.write(create(&ico_path)?)?;
    println!("wrote {}", ico_path.display());

    for size in PNG_SIZES {
        let path = brand.join(format!("nimbo-{size}.png"));
        raster::render(&tree, size, size)?
            .save_png(&path)
            .with_context(|| format!("writing {}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn installer_art(root: &Path) -> Result<()> {
    let art = root.join("packaging/windows");
    for name in ["dialog", "banner"] {
        let tree = raster::load(&art.join(format!("{name}.svg")))?;
        let size = tree.size();
        let pixmap = raster::render(&tree, size.width() as u32, size.height() as u32)?;
        let path = art.join(format!("{name}.bmp"));
        fs::write(&path, raster::bmp(&pixmap))
            .with_context(|| format!("writing {}", path.display()))?;
        println!("wrote {}", path.display());
    }
    let license = fs::read_to_string(root.join("LICENSE")).context("reading LICENSE")?;
    let path = art.join("license.rtf");
    fs::write(&path, rtf(&license)).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// Plain text as a minimal RTF document: paragraphs split on blank lines,
/// RTF control characters escaped, non-ASCII as Unicode escapes.
fn rtf(text: &str) -> String {
    let mut out = String::from("{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0\\fswiss Segoe UI;}}\\fs18\n");
    for paragraph in text.split("\n\n") {
        for ch in paragraph.trim().replace('\n', " ").chars() {
            match ch {
                '\\' | '{' | '}' => {
                    out.push('\\');
                    out.push(ch);
                }
                ch if ch.is_ascii() => out.push(ch),
                ch => {
                    let _ = write!(out, "\\u{}?", ch as u32 as i16);
                }
            }
        }
        out.push_str("\\par\\par\n");
    }
    out.push('}');
    out
}

fn msi(root: &Path) -> Result<()> {
    let version = workspace_version(root)?;
    run(
        Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(root)
            .args(["build", "--release", "--locked", "--package", "nimbo"]),
    )?;

    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .map(|dir| {
            if dir.is_absolute() {
                dir
            } else {
                root.join(dir)
            }
        })
        .unwrap_or_else(|| root.join("target"));
    let art = root.join("packaging/windows");
    let dist = target.join("dist");
    fs::create_dir_all(&dist).with_context(|| format!("creating {}", dist.display()))?;
    let msi = dist.join(format!("nimbo-{version}-windows-x64.msi"));

    let define = |name: &str, value: &Path| format!("{name}={}", value.display());
    run(Command::new("wix")
        .current_dir(root)
        .arg("build")
        .arg(art.join("nimbo.wxs"))
        .arg("-loc")
        .arg(art.join(INSTALLER_LOCALIZATION))
        .args([
            "-culture",
            INSTALLER_CULTURE,
            "-arch",
            "x64",
            "-ext",
            WIX_UI_EXTENSION,
        ])
        .args(["-d", &format!("Version={version}")])
        .args(["-d", &define("BinDir", &target.join("release"))])
        .args(["-d", &define("RootDir", root)])
        .args(["-d", &define("ArtDir", &art)])
        .arg("-o")
        .arg(&msi))?;

    let digest = Sha256::digest(fs::read(&msi).context("reading the installer")?);
    let hex = digest.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    let file_name = msi
        .file_name()
        .and_then(|name| name.to_str())
        .context("installer name is UTF-8")?;
    let checksum = dist.join(format!("{file_name}.sha256"));
    fs::write(&checksum, format!("{hex}  {file_name}\n"))
        .with_context(|| format!("writing {}", checksum.display()))?;
    println!("wrote {}\nwrote {}", msi.display(), checksum.display());
    Ok(())
}

/// The version shared by every crate, from `[workspace.package]`.
fn workspace_version(root: &Path) -> Result<String> {
    let manifest: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?.parse()?;
    manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .context("Cargo.toml has no [workspace.package] version")
}

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("starting {:?}", command.get_program()))?;
    if !status.success() {
        bail!("{:?} failed with {status}", command.get_program());
    }
    Ok(())
}

fn create(path: &Path) -> Result<fs::File> {
    fs::File::create(path).with_context(|| format!("creating {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::rtf;

    #[test]
    fn rtf_escapes_control_characters_and_non_ascii() {
        let doc = rtf("a {b} \\c\n\n\u{a9} 2026");
        assert!(doc.contains("a \\{b\\} \\\\c\\par"));
        assert!(doc.contains("\\u169? 2026"));
        assert!(doc.ends_with('}'));
    }
}

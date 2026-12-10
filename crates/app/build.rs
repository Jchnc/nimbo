//! Embeds the Windows resources: the icon GPUI loads for windows and the
//! taskbar (resource id 1), and version information. GPUI embeds the application manifest itself.

use std::env;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../..");
    let app_toml = root.join("assets/app.toml");
    let icon = root.join("assets/brand/nimbo.ico");
    for path in [&app_toml, &icon] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }

    let meta: toml::Table = std::fs::read_to_string(&app_toml)?.parse()?;
    let field = |key: &str| {
        meta.get(key)
            .and_then(toml::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("assets/app.toml is missing `{key}`"))
    };
    let name = field("name")?;
    let authors = env::var("CARGO_PKG_AUTHORS")?.replace(':', ", ");
    let description = env::var("CARGO_PKG_DESCRIPTION")?;

    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(&icon.to_string_lossy())
        .set("ProductName", &name)
        .set("FileDescription", &name)
        .set("Comments", &description)
        .set("CompanyName", &authors)
        .set(
            "LegalCopyright",
            &format!("Copyright (c) {authors}. MIT License."),
        )
        .set("OriginalFilename", "nimbo.exe")
        .set("InternalName", "nimbo");
    resource.compile()?;
    Ok(())
}

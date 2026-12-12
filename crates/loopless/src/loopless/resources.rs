//! Resources (`spec/item.md`, I12): files given to the agent, copied outside the workspace,
//! read only, checked by hash and size. Nothing is fetched from a network.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAX_FILE: u64 = 10 * 1024 * 1024;
const MAX_TOTAL: u64 = 50 * 1024 * 1024;

pub fn kind_of(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => "image",
        "md" | "txt" | "json" | "toml" | "yaml" | "yml" | "csv" | "html" | "svg" | "xml"
        | "rst" => "text",
        _ => "other",
    }
}

/// One resource as the agent sees it, and as the report records it (without `read`).
pub struct Staged {
    pub name: String,
    pub kind: &'static str,
    pub bytes: u64,
    pub sha256: String,
    pub note: Option<String>,
    pub path: PathBuf,
}

/// Copies the item's resources to `<out>/resources/`. Relative paths are from `item_dir`.
/// Any problem refuses the run: the agent must not start on half of what it was promised.
pub fn stage(item: &Value, item_dir: &Path, out: &Path) -> Result<Vec<Staged>> {
    let Some(list) = item["resources"].as_array().filter(|l| !l.is_empty()) else {
        return Ok(Vec::new());
    };
    let dest = out.join("resources");
    std::fs::create_dir_all(&dest)?;
    let (mut staged, mut total) = (Vec::new(), 0u64);
    for r in list {
        let name = r["name"].as_str().unwrap_or("");
        let valid = !name.is_empty()
            && Path::new(name).file_name().is_some_and(|f| f == name)
            && !name.starts_with('.');
        ensure!(valid, "resource name {name:?} is not a plain file name");
        ensure!(
            !staged.iter().any(|s: &Staged| s.name == name),
            "resource {name} is given twice"
        );
        let given = Path::new(r["path"].as_str().unwrap_or(""));
        let src = if given.is_absolute() {
            given.to_path_buf()
        } else {
            item_dir.join(given)
        };
        let meta = std::fs::metadata(&src)
            .map_err(|e| anyhow::anyhow!("resource {name}: cannot read {}: {e}", src.display()))?;
        ensure!(
            meta.is_file(),
            "resource {name}: {} is not a file",
            src.display()
        );
        ensure!(
            meta.len() <= MAX_FILE,
            "resource {name} is {} bytes, the limit is {MAX_FILE}",
            meta.len()
        );
        total += meta.len();
        ensure!(
            total <= MAX_TOTAL,
            "resources exceed {MAX_TOTAL} bytes in total"
        );
        let bytes = std::fs::read(&src)?;
        let sha = format!("{:x}", Sha256::digest(&bytes));
        if let Some(want) = r["sha256"].as_str()
            && want != sha
        {
            bail!("resource {name}: sha256 is {sha}, the item says {want}");
        }
        let path = dest.join(name);
        std::fs::write(&path, &bytes)?;
        set_read_only(&path)?;
        staged.push(Staged {
            name: name.to_owned(),
            kind: kind_of(name),
            bytes: meta.len(),
            sha256: sha,
            note: r["note"].as_str().map(String::from),
            path: path.canonicalize()?,
        });
    }
    Ok(staged)
}

fn set_read_only(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o444))?;
    Ok(())
}

/// The report entries; `reads` are the file paths the adapter saw read, `None` if it cannot tell.
pub fn report(staged: &[Staged], reads: Option<&[String]>) -> Value {
    Value::Array(
        staged
            .iter()
            .map(|s| {
                let read = reads.map(|rs| {
                    let abs = s.path.to_string_lossy();
                    rs.iter()
                        .any(|r| r == abs.as_ref() || r.ends_with(&format!("/resources/{}", s.name)))
                });
                json!({"name": s.name, "kind": s.kind, "bytes": s.bytes, "sha256": s.sha256, "read": read})
            })
            .collect(),
    )
}

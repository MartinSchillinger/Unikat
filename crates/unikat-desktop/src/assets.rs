//! The icons Unikat uses, on top of the default component icons.
//!
//! Only the icons listed here are embedded, not the whole Lucide catalog.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, SharedString};

icon_assets!(
    ExtraIcons,
    [
        ArrowLeft,
        ArrowLeftRight,
        ArrowRight,
        ChevronsUpDown,
        CircleStop,
        Cloud,
        Copy,
        Eye,
        FileText,
        Folder,
        FolderSearch,
        FolderTree,
        Image,
        ListChecks,
        Monitor,
        Plus,
        Save,
        ScrollText,
        Search,
        Settings,
        SlidersHorizontal,
        Trash,
        X
    ]
);

/// The asset source of the app: Unikat's extra icons, then the defaults.
pub struct UnikatAssets;

impl AssetSource for UnikatAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names after `IconName::` in Unikat's source, in the spelling of
    /// their files: `FolderTree` is `folder-tree`.
    fn used_icons(dir: &std::path::Path, icons: &mut std::collections::BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used_icons(&path, icons);
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for rest in source.split("IconName::").skip(1) {
                let name = rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
                let mut file = String::new();
                for c in name.chars() {
                    if !file.is_empty() && !c.is_ascii_lowercase() {
                        file.push('-');
                    }
                    file.push(c.to_ascii_lowercase());
                }
                if !file.is_empty() {
                    icons.insert(file);
                }
            }
        }
    }

    #[test]
    fn every_icon_unikat_uses_is_embedded() {
        let mut icons = std::collections::BTreeSet::new();
        used_icons(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut icons);
        assert!(icons.contains("sliders-horizontal"), "{icons:?}");
        let missing: Vec<_> =
            icons.into_iter().filter(|icon| UnikatAssets.load(&format!("icons/{icon}.svg")).is_err()).collect();
        assert!(missing.is_empty(), "missing in icon_assets!: {missing:?}");
    }
}

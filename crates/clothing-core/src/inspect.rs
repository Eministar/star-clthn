//! Read-only detail queries used by the MCP server and the UI: YMT contents,
//! texture previews, duplicates, issue details.

use crate::catalog::{self, FileRow, Page};
use crate::error::{CoreError, Result};
use crate::merge::parse_ymt_name;
use crate::validate::{self, IssueRow};
use gta_formats::naming::{self, Slot, SlotKind};
use gta_formats::ymt::PedVariationInfo;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YmtDrawable {
    pub index: usize,
    /// Race suffix per texture variation (components) or texture count (props).
    pub textures: Vec<String>,
    pub prop_mask: Option<u8>,
    pub owns_cloth: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YmtSlot {
    pub kind: SlotKind,
    pub slot_index: u8,
    pub code: String,
    pub drawables: Vec<YmtDrawable>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YmtDetails {
    pub path: String,
    pub format: String,
    pub dlc_name: String,
    pub gender: Option<String>,
    pub collection: Option<String>,
    pub slots: Vec<YmtSlot>,
    pub component_count: usize,
    pub prop_count: usize,
}

/// Contents of a YMT (binary, or CodeWalker XML for the read-only summary).
pub fn ymt_details(path: &Path, only_slot: Option<&str>) -> Result<YmtDetails> {
    let bytes = std::fs::read(path).map_err(|e| CoreError::io(path, e))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let parsed = parse_ymt_name(name);
    let want = |kind: SlotKind, i: u8| {
        only_slot
            .map(|s| Slot { kind, index: i }.code().eq_ignore_ascii_case(s))
            .unwrap_or(true)
    };
    let mut slots = Vec::new();
    let (format, dlc) = match PedVariationInfo::parse(&bytes) {
        Ok(y) => {
            for cid in 0..12u8 {
                let n = y.drawable_count(cid);
                if n == 0 || !want(SlotKind::Component, cid) {
                    continue;
                }
                let drawables = (0..n)
                    .filter_map(|i| y.drawable(cid, i).map(|d| (i, d)))
                    .map(|(i, d)| YmtDrawable {
                        index: i,
                        textures: d
                            .textures
                            .iter()
                            .map(|t| {
                                naming::TEXTURE_RACES
                                    .get(t[0] as usize)
                                    .unwrap_or(&"?")
                                    .to_string()
                            })
                            .collect(),
                        prop_mask: Some(d.prop_mask()),
                        owns_cloth: Some(d.owns_cloth()),
                    })
                    .collect();
                slots.push(YmtSlot {
                    kind: SlotKind::Component,
                    slot_index: cid,
                    code: Slot {
                        kind: SlotKind::Component,
                        index: cid,
                    }
                    .code()
                    .into(),
                    drawables,
                });
            }
            for aid in 0..13u8 {
                let n = y.prop_count(aid);
                if n == 0 || !want(SlotKind::Prop, aid) {
                    continue;
                }
                let drawables = (0..n)
                    .map(|i| YmtDrawable {
                        index: i,
                        textures: vec!["-".into(); y.prop_texture_count(aid, i).unwrap_or(0)],
                        prop_mask: None,
                        owns_cloth: None,
                    })
                    .collect();
                slots.push(YmtSlot {
                    kind: SlotKind::Prop,
                    slot_index: aid,
                    code: Slot {
                        kind: SlotKind::Prop,
                        index: aid,
                    }
                    .code()
                    .into(),
                    drawables,
                });
            }
            ("binary".to_string(), y.dlc_name().to_string())
        }
        Err(e) => {
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| CoreError::Invalid(format!("{name}: YMT nicht lesbar ({e})")))?;
            let list = gta_formats::ymt::parse_xml_drawables(text)
                .ok_or_else(|| CoreError::Invalid(format!("{name}: YMT nicht lesbar ({e})")))?;
            let mut by: std::collections::BTreeMap<u8, Vec<YmtDrawable>> = Default::default();
            for d in list
                .into_iter()
                .filter(|d| want(SlotKind::Component, d.component))
            {
                by.entry(d.component).or_default().push(YmtDrawable {
                    index: d.index,
                    textures: vec!["?".into(); d.textures],
                    prop_mask: Some(d.prop_mask),
                    owns_cloth: Some(d.owns_cloth),
                });
            }
            for (cid, drawables) in by {
                slots.push(YmtSlot {
                    kind: SlotKind::Component,
                    slot_index: cid,
                    code: Slot {
                        kind: SlotKind::Component,
                        index: cid,
                    }
                    .code()
                    .into(),
                    drawables,
                });
            }
            (
                "xml".to_string(),
                parsed.as_ref().map(|p| p.2.clone()).unwrap_or_default(),
            )
        }
    };
    let component_count = slots
        .iter()
        .filter(|s| s.kind == SlotKind::Component)
        .map(|s| s.drawables.len())
        .sum();
    let prop_count = slots
        .iter()
        .filter(|s| s.kind == SlotKind::Prop)
        .map(|s| s.drawables.len())
        .sum();
    Ok(YmtDetails {
        path: path.display().to_string(),
        format,
        dlc_name: dlc,
        gender: parsed.as_ref().map(|p| p.0.as_str().to_string()),
        collection: parsed.map(|p| p.2),
        slots,
        component_count,
        prop_count,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TexturePreview {
    pub png: Vec<u8>,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub levels: u8,
    pub index: usize,
    pub texture_count: usize,
}

/// PNG preview of texture `index` of a YTD file.
pub fn texture_preview(path: &Path, index: usize, max_edge: u32) -> Result<TexturePreview> {
    texture_view(path, index, 0, "rgba", Some(max_edge))
}

pub fn texture_view(path: &Path, index: usize, mip: u8, channel: &str, max_edge: Option<u32>) -> Result<TexturePreview> {
    let dict = crate::preview::read_dictionary(path)?;
    let t = dict.textures.get(index).ok_or_else(|| {
        CoreError::NotFound(format!(
            "Textur {index} (die Datei hat {})",
            dict.textures.len()
        ))
    })?;
    let mut img = crate::preview::decode(t, mip, max_edge)?;
    let component = match channel {
        "rgba" | "rgb" => None,
        "red" => Some(0),
        "green" => Some(1),
        "blue" => Some(2),
        "alpha" => Some(3),
        _ => return Err(CoreError::Invalid(format!("Unbekannter Farbkanal: {channel}"))),
    };
    if let Some(component) = component {
        for pixel in img.pixels_mut() {
            let value = pixel[component];
            pixel.0 = [value, value, value, 255];
        }
    } else if channel == "rgb" {
        for pixel in img.pixels_mut() {
            pixel[3] = 255;
        }
    }
    Ok(TexturePreview {
        png: texture_tools::png_bytes(&img).map_err(|e| CoreError::Invalid(e.to_string()))?,
        name: t.name.clone(),
        width: t.width as u32,
        height: t.height as u32,
        format: format!("{:?}", t.format),
        levels: t.levels,
        index,
        texture_count: dict.textures.len(),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub hash: String,
    pub ext: String,
    pub size: i64,
    pub files: Vec<DuplicateFile>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFile {
    pub file_id: i64,
    pub item_id: Option<i64>,
    pub path: String,
}

/// Byte-identical files (models or textures) in the project, largest first.
pub fn find_duplicates(
    conn: &Connection,
    ext: Option<&str>,
    offset: i64,
    limit: i64,
) -> Result<Page<DuplicateGroup>> {
    let ext = ext.unwrap_or("").to_ascii_lowercase();
    let filter = "WHERE hash IS NOT NULL AND ext IN ('ydd','ytd','yld') AND (?1 = '' OR ext = ?1)";
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM (SELECT hash FROM files {filter} GROUP BY hash HAVING COUNT(*) > 1)"),
        [&ext],
        |r| r.get(0),
    )?;
    let mut st = conn.prepare(&format!(
        "SELECT hash, MIN(ext), MAX(size) FROM files {filter} GROUP BY hash HAVING COUNT(*) > 1 ORDER BY MAX(size) DESC, hash LIMIT ?2 OFFSET ?3"
    ))?;
    let groups: Vec<(String, String, i64)> = st
        .query_map(params![ext, limit.clamp(1, 500), offset.max(0)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut fs =
        conn.prepare("SELECT id, item_id, abs_path FROM files WHERE hash = ?1 ORDER BY abs_path")?;
    let mut rows = Vec::new();
    for (hash, ext, size) in groups {
        let files = fs
            .query_map([&hash], |r| {
                Ok(DuplicateFile {
                    file_id: r.get(0)?,
                    item_id: r.get(1)?,
                    path: r.get(2)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        rows.push(DuplicateGroup {
            hash,
            ext,
            size,
            files,
        });
    }
    Ok(Page {
        total,
        offset,
        rows,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueDetail {
    pub issue: IssueRow,
    pub files: Vec<FileRow>,
    pub item: Option<catalog::ItemRow>,
}

pub fn issue_detail(conn: &Connection, id: i64) -> Result<IssueDetail> {
    let issue = conn
        .query_row(
            &format!("{} WHERE id = ?1", validate::ISSUE_SELECT),
            [id],
            validate::issue_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Problem {id}")))?;
    let files = issue
        .file_ids
        .iter()
        .filter_map(|f| catalog::get_file(conn, *f).ok())
        .collect();
    let item = issue
        .item_id
        .and_then(|i| catalog::get_item(conn, i).ok())
        .map(|d| d.item);
    Ok(IssueDetail { issue, files, item })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ymt_details_binary() {
        let d = tempfile::tempdir().unwrap();
        let mut y = PedVariationInfo::new_empty("mp_f_x").unwrap();
        y.add_drawable(11, &[0, 1], 1, false).unwrap();
        y.add_prop(0, 3).unwrap();
        let p = d.path().join("mp_f_freemode_01_mp_f_x.ymt");
        std::fs::write(&p, y.to_bytes().unwrap()).unwrap();
        let r = ymt_details(&p, None).unwrap();
        assert_eq!(r.format, "binary");
        assert_eq!(r.gender.as_deref(), Some("female"));
        assert_eq!(r.component_count, 1);
        assert_eq!(r.prop_count, 1);
        assert_eq!(r.slots[0].drawables[0].textures, vec!["uni", "whi"]);
        assert_eq!(ymt_details(&p, Some("p_head")).unwrap().slots.len(), 1);
    }
}

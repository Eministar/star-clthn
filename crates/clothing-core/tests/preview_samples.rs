//! Opt-in test using a locally provided pack with male/female components and props.
//! Set STAR_PREVIEW_SAMPLES to a small FiveM pack containing both YDDs and YTDs.

use clothing_core::{catalog::ItemFilter, import, jobs::JobCtx, settings::AppPaths, Engine};

#[test]
#[ignore = "requires a local real clothing pack"]
fn real_clothing_preview() {
    let source = std::env::var("STAR_PREVIEW_SAMPLES").expect("STAR_PREVIEW_SAMPLES");
    let reference: Option<serde_json::Value> = std::env::var_os("STAR_PREVIEW_CODEWALKER")
        .map(|path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap());
    let temp = tempfile::tempdir().unwrap();
    let engine = Engine::new(AppPaths::at(temp.path().join("data")));
    engine
        .create_project(temp.path().to_str(), "preview")
        .unwrap();
    let project = engine.current().unwrap();
    import::import_paths(&project, &[source.into()], 4, &JobCtx::detached()).unwrap();
    let page = engine.list_items(&ItemFilter::default(), 0, 100).unwrap();
    let mut cases = std::collections::BTreeSet::new();
    let mut variants_changed = 0;
    for row in page.rows {
        let detail = engine.get_item(row.id).unwrap();
        let (Some(model), Some(variant)) = (detail.drawables.first(), detail.variations.first())
        else {
            continue;
        };
        let info = engine.model_info(model.id).unwrap();
        let info_json = serde_json::to_value(info).unwrap();
        if let Some(reference) = &reference {
            let actual: Vec<_> = info_json
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["lodDetails"].clone())
                .collect();
            assert_eq!(
                serde_json::to_value(actual).unwrap(),
                reference[&model.file_name],
                "CodeWalker comparison for {}",
                model.file_name
            );
        }
        let geometry = engine.model_geometry(model.id, 0, None).unwrap();
        let geom_json = serde_json::to_value(geometry).unwrap();
        assert!(geom_json["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["hasUv"] == true));
        let mats = engine
            .model_textures(model.id, 0, Some(variant.file.id), 1024)
            .unwrap();
        let maps_json = serde_json::to_value(mats).unwrap();
        println!(
            "{} {:?} maps={} warnings={}",
            model.file_name,
            info_json[0]["lods"],
            maps_json["images"].as_object().unwrap().len(),
            maps_json["warnings"]
        );
        assert!(
            maps_json["materials"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["diffuse"].is_string()),
            "{}",
            model.file_name
        );
        let front = engine
            .render_model(model.id, 0, None, Some(variant.file.id), "front", 192)
            .unwrap();
        let back = engine
            .render_model(model.id, 0, None, Some(variant.file.id), "back", 192)
            .unwrap();
        assert_ne!(front.png, back.png);
        if let Some(alternate) = detail.variations.get(1) {
            let other = engine
                .render_model(model.id, 0, None, Some(alternate.file.id), "front", 192)
                .unwrap();
            if front.png != other.png {
                variants_changed += 1;
            }
        }
        let thumb = engine
            .clothing_thumbnail(row.id, Some(variant.file.id), "model", false, 32)
            .unwrap();
        let hit = engine
            .clothing_thumbnail(row.id, Some(variant.file.id), "model", false, 32)
            .unwrap();
        assert_eq!(thumb.kind, "model");
        assert_eq!(thumb.png, hit.png);
        cases.insert((row.gender, row.kind));
    }
    assert_eq!(cases.len(), 4, "{cases:?}");
    assert!(variants_changed > 0, "no rendered variant changed");
    println!("{variants_changed} distinct variant pairs");
}

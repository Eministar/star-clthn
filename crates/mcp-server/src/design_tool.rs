use super::*;

fn design(ctx: &CallCtx, a: &Value) -> R {
    let engine = &ctx.server.engine;
    let item = item_id(a)?;
    let detail = engine.get_item(item).map_err(err)?;
    let model = detail.drawables.first().ok_or("Das Kleidungsstück enthält kein YDD.")?;
    let base = match a_i64(a, "variantFileId") {
        Some(id) => detail.variations.iter().find(|v| v.file.id == id),
        None => detail.variations.first(),
    }
    .ok_or("Diese Farbe gehört nicht zum Kleidungsstück.")?;
    let mut elements = a["elements"].clone();
    for e in elements.as_array_mut().ok_or("elements")? {
        if e["kind"] == "image" {
            let path = check_path(ctx, req_str(e, "path")?)?;
            clothing_core::texstudio::layers::read_image(&path).map_err(err)?;
            e["path"] = json!(path);
        } else if e["kind"] == "text" {
            req_str(e, "text")?;
        }
    }
    let mut answer = crate::live::design(
        ctx,
        json!({
            "project": engine.current().map_err(err)?.root,
            "itemId": item, "modelId": model.id, "variantId": base.file.id,
            "file": base.file.abs_path, "elements": elements,
        }),
    )?;
    let images = answer["images"]
        .take()
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let png = base64::engine::general_purpose::STANDARD.decode(i["png"].as_str()?).ok()?;
            Some((png, format!("Design · {}", i["view"].as_str()?)))
        })
        .collect();
    Ok(ToolOutput {
        data: json!({
            "stagedFile": answer["stagedFile"], "notes": answer["notes"],
            "next": "Noch nichts am Pack geändert. Ergebnis zeigen, dann preview_add_texture_variation mit files=[stagedFile] planen und nach Bestätigung anwenden."
        }),
        images,
    })
}

pub(super) fn tool() -> ToolDef {
    let element = obj(
        json!({
            "kind": en("Art", &["image","text","rect","ellipse"]),
            "path": s("Bilddatei bei image (PNG, JPG, WEBP)"),
            "text": s("Text bei text"),
            "color": s("Farbe als #rrggbb"),
            "font": en("Schrift", &["Segoe UI","Arial","Impact","Georgia","Consolas"]),
            "view": en("Seite des Modells, Standard front", &["front","back","left","right"]),
            "x": int("Position in dieser Ansicht: -100 linker Rand, 0 Mitte, 100 rechter Rand", -100, 100),
            "y": int("Position in dieser Ansicht: -100 unten, 0 Mitte, 100 oben", -100, 100),
            "width": int("Breite in Millimetern auf der Kleidung", 5, 1000),
            "angle": int("Drehung in Grad im Uhrzeigersinn", -180, 180),
            "opacity": int("Deckkraft in Prozent", 1, 100),
        }),
        &["kind"],
    );
    def(
        "design_clothing",
        "Kleidung gestalten",
        McpPermission::Edit,
        false,
        false,
        "Logos, Bilder, Texte und Formen direkt auf das 3D-Modell setzen. Der Nutzer sieht im Live-Fenster zu. Immer die vollständige Liste der Elemente senden, von unten nach oben; bereits gezeigte bleiben stehen. Ohne x und y kommt ein Element vorne auf Brust oder Oberschenkel. Liefert Bilder jeder benutzten Seite und eine vorbereitete YTD (stagedFile). Das Pack ändert sich erst über preview_add_texture_variation oder preview_variant_change.",
        obj(
            json!({
                "itemId": int("Kleidungsstück", 1, i64::MAX),
                "variantFileId": int("YTD-Datei-ID der Farbe, auf der gestaltet wird. Standard: erste Farbe", 1, i64::MAX),
                "elements": arr("Alle Elemente", element, 20),
            }),
            &["itemId", "elements"],
        ),
        design,
    )
}

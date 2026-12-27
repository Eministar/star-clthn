use super::*;
use clothing_core::texstudio::{layers, Studio};

fn key(ctx: &CallCtx, a: &Value) -> Result<String, String> {
    let path = file_by_id(ctx, a_i64(a, "fileId").ok_or("fileId")?)?;
    let i = a_i64(a, "index").ok_or("index")? as usize;
    let info = Studio::open(&path).map_err(err)?.info();
    let tex = info.textures.get(i).ok_or("index")?;
    Ok(json!([path, tex.name, tex.width, tex.height, tex.content_hash]).to_string())
}
fn read(ctx: &CallCtx, a: &Value) -> R {
    let k = key(ctx, a)?;
    let mut value = layers::read(&ctx.server.engine, &k).map_err(err)?;
    value["source"] = json!(blake3::hash(k.as_bytes()).to_hex().to_string());
    if value["document"]
        .as_str()
        .is_some_and(|s| s.len() > 128 * 1024)
    {
        value["document"] = Value::Null;
        value["tooLarge"] = json!(true);
    }
    ok(value)
}
fn save(ctx: &CallCtx, a: &Value) -> R {
    let raw = req_str(a, "document")?;
    let k = key(ctx, a)?;
    if req_str(a, "source")? != blake3::hash(k.as_bytes()).to_hex().as_str() {
        return Err("Texture changed".into());
    }
    let rev = a_i64(a, "revision").ok_or("revision")?;
    if raw.len() > 128 * 1024
        || layers::read(&ctx.server.engine, &k).map_err(err)?["document"]
            .as_str()
            .is_some_and(|s| s.len() > 128 * 1024)
    {
        return Err("Use desktop for large drafts".into());
    }
    let revision = layers::save(&ctx.server.engine, &k, rev, raw).map_err(err)?;
    ok(json!({"revision":revision}))
}

pub(super) fn read_tool() -> ToolDef {
    def(
        "get_layer_document",
        "Ebenenprojekt",
        McpPermission::Read,
        true,
        false,
        "Lokalen Entwurf zur aktuellen YTD lesen. Maximal 128 KiB.",
        obj(
            json!({"fileId":int("YTD",1,i64::MAX),"index":int("Texturindex",0,65535)}),
            &["fileId", "index"],
        ),
        read,
    )
}
pub(super) fn save_tool() -> ToolDef {
    def("save_layer_document","Ebenenprojekt speichern",McpPermission::Edit,false,true,"JSON-Liste mit Studio-Ebenen speichern. Vorher get_layer_document aufrufen. Schreibt keine YTD.",obj(json!({"fileId":int("YTD",1,i64::MAX),"index":int("Texturindex",0,65535),"revision":int("Revision",0,i64::MAX),"source":s("Identität aus get_layer_document"),"document":s("JSON-Ebenenliste, maximal 128 KiB")}),&["fileId","index","revision","source","document"]),save)
}

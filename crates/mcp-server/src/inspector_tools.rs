fn inspector_defs() -> Vec<ToolDef> {
    use McpPermission::Full;
    let pick = obj(
        json!({"itemId":int("Item",1,i64::MAX),"variantId":int("YTD",1,i64::MAX)}),
        &["itemId"],
    );
    vec![
        def("preview_fivem","FiveM-Test planen",Full,true,false,
            "Lokalen Einzeltest vorbereiten. inspect liest aktuelle Slots. check und apply benötigen projectId und picks. Foto nur mit zusätzlicher Freigabe im Spiel.",
            obj(json!({"action":en("Test",&["inspect","check","apply"]),"projectId":s("Projekt-ID"),"picks":arr("Auswahl",pick,25),"photo":bool_("Screenshot anfordern")}),&["action"]),
            |ctx,a|{
                let plan=crate::inspector::plan(&ctx.server.engine,a.clone())?;
                let summary=plan["payload"].clone();
                plan_reply(ctx,"inspector",true,PlanPayload::Inspector(plan),summary,&[],"apply_plan")
            }),
        def("get_fivem_result","FiveM-Testbericht",Full,true,false,
            "Lokalen letzten Test und Wartestatus lesen. Screenshot nur mit passender screenshotId aus report.id.",
            obj(json!({"screenshotId":s("Test-ID für PNG")}),&[]),
            |_,a|{
                let mut out=ToolOutput::json(crate::inspector::status());
                if let Some(id)=a_str(a,"screenshotId"){
                    let data=crate::inspector::image(id)?;
                    out.images.push((base64::engine::general_purpose::STANDARD.decode(data).map_err(|e|e.to_string())?,"FiveM".into()));
                }
                Ok(out)
            }),
    ]
}

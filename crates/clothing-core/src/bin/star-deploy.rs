use clothing_core::{deploy, jobs::JobCtx, sync};
use std::path::Path;
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, remote] if matches!(cmd.as_str(), "prestart" | "rollback" | "cancel") => {
            println!("{}", deploy::activate(Path::new(remote), cmd)?)
        }
        [cmd, local, remote] if cmd == "stage" => {
            let project = tempfile::tempdir().map_err(|e| e.to_string())?;
            let l =
                sync::add_link(project.path(), "CLI", local, remote).map_err(|e| e.to_string())?;
            let link = sync::find(project.path(), &l.id).map_err(|e| e.to_string())?;
            let ctx = JobCtx::detached();
            let st = sync::status(&link, &ctx).map_err(|e| e.to_string())?;
            let resolve = st
                .entries
                .iter()
                .map(|e| e.path.clone())
                .collect::<Vec<_>>();
            let p = deploy::plan(&link, &resolve, &ctx)?;
            println!("{:?}", deploy::stage(&link, &resolve, &p.digest, &ctx)?)
        }
        _ => {
            return Err(
                "star-deploy prestart|rollback|cancel RESOURCE oder stage LOCAL RESOURCE".into(),
            )
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

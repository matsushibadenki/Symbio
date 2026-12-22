use std::io::{self, BufRead, Read, Write};
use symbio_cli::{mcp, research};
use symbio_core::{AppCore, Project, ProjectStore, Request};
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "research") {
        let [_, provider, model, rest @ ..] = args.as_slice() else {
            return Err(
                "usage: symbio-cli research openai|gemini|local MODEL [LOCAL_BASE_URL] [--intersections] < PROMPT"
                    .into(),
            );
        };
        let provider: research::Provider = serde_json::from_value(serde_json::json!(provider))?;
        let (rest, intersections) = match rest.split_last() {
            Some((flag, args)) if flag == "--intersections" => (args, true),
            _ => (rest, false),
        };
        if !rest.is_empty() && !(rest.len() == 1 && matches!(provider, research::Provider::Local)) {
            return Err("the optional base URL is only for the local provider".into());
        }
        let mut prompt = String::new();
        io::stdin()
            .take(research::MAX_PROMPT as u64 + 1)
            .read_to_string(&mut prompt)?;
        let report = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(research::run_mode(
                provider,
                model,
                &prompt,
                rest.first().map(String::as_str),
                None,
                intersections,
            ))?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        if intersections
            && let Some(code) = report
                .evidence
                .first()
                .and_then(|e| e.result["error"]["code"].as_str())
        {
            return Err(code.into());
        }
        return Ok(());
    }
    if args.first().is_some_and(|command| command == "mcp") {
        let mut options = &args[1..];
        if options.is_empty() {
            return mcp::serve(io::stdin().lock(), io::stdout().lock());
        }
        let follow = matches!(options.len(), 3 | 5)
            && options.last().is_some_and(|arg| arg == "--follow-saves");
        if follow {
            options = &options[..options.len() - 1];
        }
        let (path, branch) = match options {
            [flag, path] if flag == "--read-project" => (path, None),
            [flag, path, branch_flag, branch]
                if flag == "--read-project" && branch_flag == "--branch" =>
            {
                (path, Some(branch.as_str()))
            }
            _ => return Err(
                "usage: symbio-cli mcp [--read-project PROJECT [--branch NAME] [--follow-saves]]"
                    .into(),
            ),
        };
        return mcp::serve_project(
            io::stdin().lock(),
            io::stdout().lock(),
            path,
            branch,
            follow,
        );
    }
    if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "export-mathjson" | "export-openmath"))
        && args.len() == 3
    {
        let mut store = ProjectStore::open(&args[1])?;
        let core = AppCore::new(store.load()?.ok_or("project not found")?)?;
        let id = core.project().current().selected.ok_or("select a cell")?;
        if args[0] == "export-openmath" {
            symbio_core::openmath::write_new(
                &args[2],
                &symbio_core::openmath::export(core.project(), id)?,
            )?;
        } else {
            symbio_core::mathjson::write_new(
                &args[2],
                &symbio_core::mathjson::export(core.project(), id)?,
            )?;
        }
        return Ok(());
    }
    if args.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "import-mathjson" | "import-openmath" | "import-wolfram"
        )
    }) && args.len() == 3
    {
        let mut core = if args[0] == "import-wolfram" {
            let path = std::path::Path::new(&args[1]);
            let format =
                symbio_core::wolfram::Format::from_path(path).ok_or("expected .nb, .wl or .m")?;
            let import = symbio_core::wolfram::read(path, format)?;
            if import.skipped_inputs > 0 {
                eprintln!(
                    "Wolfram inputs requiring manual review: {}",
                    import.skipped_inputs
                );
            }
            import.core
        } else {
            let bytes = symbio_core::mathjson::read(&args[1])?;
            if args[0] == "import-openmath" {
                symbio_core::openmath::import(&bytes)?
            } else {
                symbio_core::mathjson::import(&bytes)?
            }
        };
        let mut store = ProjectStore::open(&args[2])?;
        if store.load()?.is_some() {
            return Err("destination exists".into());
        }
        store.save(core.project())?;
        core.mark_saved();
        println!("{}", serde_json::to_string_pretty(&core.snapshot())?);
        return Ok(());
    }
    if args.first().is_some_and(|s| s == "verify-reproduction")
        && (args.len() == 2 || (args.len() == 3 && args[2] == "--allow-cas"))
    {
        let report = symbio_core::reproduction::verify_with_cas(
            &symbio_core::reproduction::read(&args[1])?,
            args.len() == 3,
        )?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        if !report.reproduced {
            return Err("reproduction incomplete or mismatched".into());
        }
        return Ok(());
    }
    if args.first().is_some_and(|s| s == "export-reproduction") && args.len() == 3 {
        let mut store = ProjectStore::open(&args[1])?;
        let core = AppCore::new(store.load()?.ok_or("project not found")?)?;
        let package = symbio_core::reproduction::capture(core.project())?;
        symbio_core::reproduction::write_new(&args[2], &package)?;
        println!("{}", package.sha256);
        return Ok(());
    }
    if args.len() != 2 || !["init", "inspect", "serve"].contains(&args[0].as_str()) {
        return Err("usage: symbio-cli mcp [--read-project PROJECT [--branch NAME] [--follow-saves]] | research PROVIDER MODEL [LOCAL_BASE_URL] | import-wolfram FILE NEW_PROJECT | import-openmath XML NEW_PROJECT | export-openmath PROJECT XML | import-mathjson JSON NEW_PROJECT | export-mathjson PROJECT JSON | init|inspect|serve PROJECT | export-reproduction PROJECT PACKAGE | verify-reproduction PACKAGE [--allow-cas]".into());
    }
    let mut store = ProjectStore::open(&args[1])?;
    let project = match store.load()? {
        Some(p) => {
            if args[0] == "init" {
                return Err("project already exists".into());
            }
            p
        }
        None if args[0] == "init" => {
            let p = Project::new("Polynomial study")?;
            store.save(&p)?;
            p
        }
        None => return Err("project not found".into()),
    };
    let mut core = AppCore::new(project)?;
    if args[0] != "serve" {
        println!("{}", serde_json::to_string_pretty(&core.snapshot())?);
        return Ok(());
    }
    // Newline-delimited JSON protocol, explicit caller-requested writes; no networking.
    let mut input = io::stdin().lock();
    loop {
        let mut line = Vec::new();
        let n = (&mut input).take(65537).read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if n > 65536 {
            return Err("request exceeds 64 KiB".into());
        }
        let response = (|| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
            let v: serde_json::Value = serde_json::from_slice(&line)?;
            match v.get("method").and_then(|v| v.as_str()) {
                Some("math.compare_branches") => {
                    #[derive(serde::Deserialize)]
                    #[serde(deny_unknown_fields)]
                    struct Compare {
                        method: String,
                        base: String,
                        target: String,
                    }
                    let request: Compare = serde_json::from_value(v)?;
                    debug_assert_eq!(request.method, "math.compare_branches");
                    Ok(serde_json::to_value(symbio_core::comparison::compare(
                        core.project(),
                        &request.base,
                        &request.target,
                    )?)?)
                }
                Some("math.inspect") => {
                    if let Some(id) = v.get("id").and_then(|v| v.as_u64()) {
                        Ok(core.inspect(id)?)
                    } else {
                        Ok(serde_json::to_value(core.snapshot())?)
                    }
                }
                Some("math.preview_latex") => {
                    let source = v
                        .get("source")
                        .and_then(|s| s.as_str())
                        .ok_or("source must be a string")?;
                    Ok(serde_json::to_value(core.preview_latex(
                        source,
                        v.get("id").and_then(|id| id.as_u64()),
                    )?)?)
                }
                Some("math.export") => Ok(serde_json::to_value(core.project())?),
                Some("math.save") => {
                    store.save(core.project())?;
                    core.mark_saved();
                    Ok(serde_json::to_value(core.snapshot())?)
                }
                _ => {
                    let request: Request = serde_json::from_value(v)?;
                    Ok(serde_json::to_value(core.apply(request)?)?)
                }
            }
        })();
        let out = match response {
            Ok(v) => serde_json::json!({"ok":true,"result":v}),
            Err(e) => serde_json::json!({"ok":false,"error":e.to_string()}),
        };
        println!("{out}");
        io::stdout().flush()?;
    }
    Ok(())
}

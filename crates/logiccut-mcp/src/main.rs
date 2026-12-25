use logiccut_mcp::{LogicCutRunner, McpServer, MockLogicCutRunner, ProcessLogicCutRunner};
use obs_bridge::{LibObsBackend, MockBackend, ObsController, StudioBackend};
use std::io::{self, BufRead, Write};

fn serve<B: StudioBackend, R: LogicCutRunner>(mut server: McpServer<B, R>) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        if let Some(response) = server.handle_request(&line?) {
            writeln!(stdout, "{response}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}
fn run<B: StudioBackend>(backend: B, process: bool) -> Result<(), Box<dyn std::error::Error>> {
    let controller = ObsController::new(backend);
    if process {
        serve(McpServer::new(
            controller,
            ProcessLogicCutRunner::from_env().map_err(io::Error::other)?,
        ))?;
    } else {
        serve(McpServer::new(controller, MockLogicCutRunner::default()))?;
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.as_slice() == ["--studio"] {
        // Keep the capture runtime in the editor process. This subcommand
        // forwards stdio to the paired desktop implementation in this build.
        let executable = std::env::current_exe()?;
        let folder = executable
            .parent()
            .ok_or("Missing installation directory")?;
        let studio = folder.join(format!("logiccut-studio{}", std::env::consts::EXE_SUFFIX));
        if !std::fs::symlink_metadata(&studio).is_ok_and(|entry| entry.is_file()) {
            return Err("Keep logiccut-studio alongside logiccut-mcp to use --studio.".into());
        }
        let status = std::process::Command::new(studio)
            .arg("--studio-mcp")
            .status()?;
        std::process::exit(status.code().unwrap_or(1));
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("logiccut-mcp --studio\nConnect via the desktop's temporary Connected apps grant. Use this flag by itself.");
        eprintln!("logiccut-mcp [--real] [--process-logiccut]\nDefault: mock studio and runner. --real initializes a separate libobs session. --process-logiccut requires LOGICCUT_SCRIPT; optional LOGICCUT_PYTHON.");
        return Ok(());
    }
    if args
        .iter()
        .any(|a| a != "--real" && a != "--process-logiccut")
    {
        return Err("unknown argument; use --help".into());
    }
    let process = args.iter().any(|a| a == "--process-logiccut");
    if args.iter().any(|a| a == "--real") {
        run(LibObsBackend::load_default()?, process)
    } else {
        run(MockBackend::default(), process)
    }
}

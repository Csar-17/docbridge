use crate::{EngineEvent, EngineRunner, Job};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
fn bind_tree(child: &std::process::Child) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    // El hijo espera la petición por stdin. No puede lanzar un conversor antes de la asignación.
    // SAFETY: el handle es nuevo, queda bajo RAII y no se hereda. Los dos handles
    // siguen vivos durante las llamadas y limits tiene el tamaño de la estructura Win32.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let owned = OwnedHandle::from_raw_handle(raw);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(owned)
    }
}

fn read_log(mut stderr: impl Read) -> String {
    let mut tail = Vec::new();
    let mut chunk = [0; 4096];
    while let Ok(n) = stderr.read(&mut chunk) {
        if n == 0 {
            break;
        }
        tail.extend_from_slice(&chunk[..n]);
        if tail.len() > 16384 {
            tail.drain(..tail.len() - 16384);
        }
    }
    String::from_utf8_lossy(&tail).into_owned()
}

pub(crate) fn execute(
    runner: EngineRunner,
    job: Job,
    cancel: &AtomicBool,
    notify: impl Fn(EngineEvent) + Send + 'static,
) -> io::Result<bool> {
    let parent = job
        .inputs
        .first()
        .and_then(|p| p.parent())
        .unwrap_or(Path::new("."));
    let folder = job.output_dir.as_deref().unwrap_or(parent);
    fs::create_dir_all(folder)?;
    let scratch = tempfile::Builder::new()
        .prefix(".tmp_docbridge_")
        .tempdir_in(folder)?;
    let dir = std::path::absolute(scratch.path())?;
    let payload = serde_json::to_vec(&job)?;
    let mut cmd = Command::new(&runner.python_path);
    cmd.arg(&runner.engine_path)
        .arg("run")
        .env("PYTHONUTF8", "1")
        .env("DOCBRIDGE_SCRATCH", &dir)
        .env("TMP", &dir)
        .env("TEMP", &dir)
        .env("TMPDIR", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    #[cfg(windows)]
    let tree = bind_tree(&child).inspect_err(|_| {
        let _ = child.kill();
        let _ = child.wait();
    })?;
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let logs = thread::spawn(move || read_log(stderr));
    let reader = thread::spawn(move || -> io::Result<(bool, bool)> {
        let mut done = false;
        let mut failed = false;
        for line in BufReader::new(stdout).lines() {
            let event = EngineEvent::parse(&line?)?;
            match event {
                EngineEvent::Done => done = true,
                EngineEvent::Error { .. } => failed = true,
                _ => {}
            }
            notify(event);
        }
        Ok((done, failed))
    });
    let result = (|| {
        child.stdin.take().unwrap().write_all(&payload)?;
        let mut requested = None;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            if cancel.load(Ordering::Acquire) {
                let start = requested.get_or_insert_with(|| {
                    let _ = fs::write(dir.join("cancel"), []);
                    Instant::now()
                });
                if start.elapsed() >= Duration::from_millis(600) {
                    child.kill()?;
                    return child.wait();
                }
            }
            thread::sleep(Duration::from_millis(35));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    drop(tree);
    let log = logs.join().unwrap_or_default();
    let parsed = reader
        .join()
        .map_err(|_| io::Error::other("Error en el lector del motor."))?;
    let cancelled = cancel.load(Ordering::Acquire);
    if cancelled && !matches!(parsed, Ok((true, false))) {
        return Ok(false);
    }
    let status = result?;
    let (done, failed) = parsed?;
    if failed {
        return Ok(false);
    }
    if !status.success() || !done {
        return Err(io::Error::other(format!(
            "El proceso terminó sin confirmar el resultado ({status}). {log}"
        )));
    }
    Ok(true)
}

use crate::EngineRunner;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
};

#[derive(Clone, Serialize)]
pub struct Job {
    pub operation: String,
    pub target: String,
    pub inputs: Vec<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub name: Option<String>,
    pub options: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub enum EngineEvent {
    Progress {
        percent: u8,
        current_file: PathBuf,
        message: String,
    },
    FileDone {
        input: PathBuf,
        output: PathBuf,
        bytes_before: u64,
        bytes_after: u64,
    },
    Warning {
        message: String,
    },
    Error {
        message: String,
        #[serde(default)]
        detail: String,
    },
    Done,
}

impl EngineEvent {
    pub fn parse(line: &str) -> io::Result<Self> {
        let event: Self = serde_json::from_str(line)?;
        if matches!(event, Self::Progress { percent: 101.., .. }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Progreso fuera de rango.",
            ));
        }
        Ok(event)
    }
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Status {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pendiente",
            Self::Running => "Procesando",
            Self::Completed => "Completado",
            Self::Failed => "Error",
            Self::Cancelled => "Cancelado",
        }
    }
}

pub struct Entry {
    pub job: Job,
    pub status: Status,
    pub percent: u8,
    pub message: String,
    pub warnings: Vec<String>,
    pub detail: String,
    pub outputs: Vec<PathBuf>,
    pub before: u64,
    pub after: u64,
}

impl Entry {
    fn new(job: Job) -> Self {
        Self {
            job,
            status: Status::Pending,
            percent: 0,
            message: String::new(),
            warnings: vec![],
            detail: String::new(),
            outputs: vec![],
            before: 0,
            after: 0,
        }
    }

    fn update(&mut self, event: EngineEvent) {
        match event {
            EngineEvent::Progress {
                percent,
                message,
                current_file,
            } => {
                self.percent = percent;
                self.message = if self.job.inputs.len() > 1 {
                    format!(
                        "{} · {message}",
                        current_file
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                } else {
                    message
                };
            }
            EngineEvent::FileDone {
                output,
                bytes_before,
                bytes_after,
                ..
            } => {
                self.before = bytes_before;
                self.after += bytes_after;
                self.outputs.push(output);
            }
            EngineEvent::Warning { message } => self.warnings.push(message),
            EngineEvent::Error { message, detail } => {
                self.message = message;
                self.detail = detail;
            }
            EngineEvent::Done => {} // El código de salida se comprueba antes de confirmar.
        }
    }

    fn finish(&mut self, result: io::Result<bool>, cancelled: bool) {
        self.status = match result {
            Ok(true) => {
                self.percent = 100;
                self.message.clear();
                Status::Completed
            }
            _ if cancelled => {
                self.message.clear();
                Status::Cancelled
            }
            Ok(false) => Status::Failed,
            Err(err) => {
                self.message =
                    "No se pudo ejecutar el trabajo. Comprueba el motor y la carpeta de salida."
                        .into();
                self.detail = err.to_string();
                Status::Failed
            }
        };
        if self.status != Status::Failed {
            self.job.options = serde_json::Value::Null;
        }
    }
}

enum Update {
    Event(EngineEvent),
    Finished(io::Result<bool>),
}

struct Worker {
    index: usize,
    rx: mpsc::Receiver<Update>,
    cancel: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Un proceso a la vez para mantener acotada la memoria del lote.
#[derive(Default)]
pub struct Batch {
    entries: Vec<Entry>,
    active: Option<Worker>,
}

impl Batch {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn running(&self) -> bool {
        self.active.is_some()
    }
    pub fn enqueue(&mut self, job: Job) {
        self.entries.push(Entry::new(job));
    }
    pub fn retry_failed(&mut self) {
        for entry in &mut self.entries {
            if entry.status == Status::Failed {
                *entry = Entry::new(entry.job.clone());
            }
        }
    }
    pub fn clear_finished(&mut self) {
        if !self.running() {
            self.entries.retain(|entry| entry.status == Status::Pending);
        }
    }
    pub fn cancel(&mut self, all: bool) {
        if let Some(worker) = &self.active {
            worker.cancel.store(true, Ordering::Release);
        }
        if all {
            for entry in &mut self.entries {
                if entry.status == Status::Pending {
                    entry.finish(Ok(false), true);
                }
            }
        }
    }

    pub fn poll(&mut self, runner: Option<&EngineRunner>, wake: impl Fn() + Send + Sync + 'static) {
        if let Some(worker) = &self.active {
            let entry = &mut self.entries[worker.index];
            loop {
                match worker.rx.try_recv() {
                    Ok(Update::Event(e)) => entry.update(e),
                    Ok(Update::Finished(result)) => {
                        entry.finish(result, worker.cancel.load(Ordering::Acquire));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        entry.finish(Err(io::Error::other("El trabajador se detuvo.")), false);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                }
            }
            self.active = None;
        }
        let Some(runner) = runner.cloned() else {
            return;
        };
        let Some(index) = self
            .entries
            .iter()
            .position(|e| e.status == Status::Pending)
        else {
            return;
        };
        self.entries[index].status = Status::Running;
        let job = self.entries[index].job.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let handle = thread::spawn(move || {
            let sender = tx.clone();
            let wake = Arc::new(wake);
            let repaint = wake.clone();
            let result = crate::process::execute(runner, job, &flag, move |event| {
                let _ = sender.send(Update::Event(event));
                repaint();
            });
            let _ = tx.send(Update::Finished(result));
            wake();
        });
        self.active = Some(Worker {
            index,
            rx,
            cancel,
            handle: Some(handle),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol() {
        for line in [
            r#"{"type":"Progress","percent":3,"current_file":"ñ.pdf","message":"Leyendo"}"#,
            r#"{"type":"FileDone","input":"a","output":"b","bytes_before":8,"bytes_after":4}"#,
            r#"{"type":"Warning","message":"Fuente"}"#,
            r#"{"type":"Error","message":"Error"}"#,
            r#"{"type":"Done"}"#,
        ] {
            assert!(EngineEvent::parse(line).is_ok());
        }
        for line in [
            "no json",
            r#"{"type":"DoneX"}"#,
            r#"{"type":"Progress","percent":105,"message":"","current_file":"a"}"#,
        ] {
            assert!(EngineEvent::parse(line).is_err());
        }
    }

    fn job() -> Job {
        Job {
            operation: "convert".into(),
            target: "json".into(),
            inputs: vec!["ejemplo.csv".into()],
            output_dir: None,
            name: None,
            options: serde_json::json!({}),
        }
    }

    #[test]
    fn retry_only_errors() {
        let mut batch = Batch::default();
        for _ in 0..3 {
            batch.enqueue(job());
        }
        batch.entries[0].finish(Ok(true), false);
        batch.entries[1].finish(Ok(false), false);
        batch.cancel(true);
        batch.retry_failed();
        assert_eq!(
            batch.entries.iter().map(|e| e.status).collect::<Vec<_>>(),
            [Status::Completed, Status::Pending, Status::Cancelled]
        );
    }

    #[test]
    fn local_engine_end_to_end() {
        use std::{
            fs,
            time::{Duration, Instant},
        };
        let Some(python) = crate::detect_python(None).0 else {
            return;
        };
        let script =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../engine/docbridge_engine.py");
        let runner = EngineRunner::new(python, script);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("datos con ñ.csv");
        fs::write(&file, "Ciudad\nBogotá\n").unwrap();
        assert!(runner.capabilities().unwrap().data.supports("csv", "json"));
        assert_eq!(
            runner.inspect(std::slice::from_ref(&file)).unwrap()[0].format,
            "csv"
        );
        let mut batch = Batch::default();
        batch.enqueue(Job {
            inputs: vec![file.clone()],
            target: "xyz".into(),
            ..job()
        });
        batch.enqueue(Job {
            inputs: vec![file.clone()],
            ..job()
        });
        let started = Instant::now();
        loop {
            batch.poll(Some(&runner), || {});
            if !batch.running() {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(batch.entries[0].status, Status::Failed);
        assert!(batch.entries[0].message.contains("xyz"));
        let row = &batch.entries[1];
        assert_eq!(
            row.status,
            Status::Completed,
            "{} {}",
            row.message,
            row.detail
        );
        assert_eq!(row.percent, 100);
        assert_eq!(row.outputs.len(), 1);
        assert!(fs::read_to_string(&row.outputs[0])
            .unwrap()
            .contains("Bogotá"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    #[cfg(windows)]
    fn windows_job_kills_descendants_and_cleans_staging() {
        use std::{
            fs,
            time::{Duration, Instant},
        };
        let Some(python) = crate::detect_python(None).0 else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("test.py");
        fs::write(
            &script,
            r#"
import json, sys, time, subprocess
from pathlib import Path
folder = Path(json.load(sys.stdin)["output_dir"])
code = "import sys,time; f=open(sys.argv[1],'w'); f.write('ok'); f.flush(); time.sleep(20)"
subprocess.Popen([sys.executable, "-c", code, str(folder/"locked")])
time.sleep(20)
"#,
        )
        .unwrap();
        let runner = EngineRunner::new(python, script);
        let mut batch = Batch::default();
        batch.enqueue(Job {
            output_dir: Some(dir.path().to_owned()),
            ..job()
        });
        batch.poll(Some(&runner), || {});
        let start = Instant::now();
        let marker = dir.path().join("locked");
        while !marker.exists() && start.elapsed() < Duration::from_secs(6) {
            thread::sleep(Duration::from_millis(25));
        }
        assert!(marker.is_file());
        batch.cancel(true);
        while batch.running() && start.elapsed() < Duration::from_secs(10) {
            batch.poll(Some(&runner), || {});
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(batch.entries[0].status, Status::Cancelled);
        fs::remove_file(marker).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

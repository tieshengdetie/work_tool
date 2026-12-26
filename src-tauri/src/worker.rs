use crate::{models::AppResult, registry::Package};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
};

const MAX_MESSAGE: u64 = 36 * 1024 * 1024;

pub struct Workers {
    directory: PathBuf,
    processes: Mutex<BTreeMap<String, WorkerSlot>>,
}
type WorkerSlot = Arc<Mutex<Option<Process>>>;
struct Process {
    release: [u8; 32],
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    _executable: tempfile::TempDir,
}
#[derive(Deserialize)]
struct Response {
    ok: bool,
    data: Option<Value>,
    error: Option<String>,
}
impl Workers {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            processes: Mutex::new(BTreeMap::new()),
        }
    }
    pub async fn execute(
        &self,
        package: &Package,
        operation: &str,
        args: Value,
    ) -> AppResult<Value> {
        let id = &package.manifest.id;
        if !package.official || !package.has_worker() {
            return Err("缺少已验证的工作进程".into());
        }
        let payload =
            serde_json::to_vec(&json!({ "version": 1, "operation": operation, "args": args }))
                .map_err(|_| "无法编码工作进程请求")?;
        if payload.len() as u64 >= MAX_MESSAGE {
            return Err("工作进程请求过大".into());
        }
        let slot = {
            let mut processes = self.processes.lock().await;
            processes.entry(id.clone()).or_default().clone()
        };
        let mut current = slot.lock().await;
        if current
            .as_ref()
            .is_none_or(|process| process.release != package.digest)
        {
            let binary = package.worker_binary()?;
            *current = Some(Process::start(&self.directory, &binary, package.digest)?);
        }
        let process = current.as_mut().unwrap();
        let deadline = if operation == "machine_judge" {
            190
        } else {
            45
        };
        let response =
            tokio::time::timeout(Duration::from_secs(deadline), process.call(&payload)).await;
        match response {
            Ok(Ok(response)) if response.ok => Ok(response.data.unwrap_or(Value::Null)),
            Ok(Ok(response)) => Err(response.error.unwrap_or_else(|| "工作进程拒绝请求".into())),
            _ => {
                if let Some(mut process) = current.take() {
                    let _ = process.child.kill().await;
                }
                Err("工作进程未完成请求，请重试".into())
            }
        }
    }
    pub async fn stop(&self, id: &str) {
        let slot = self.processes.lock().await.remove(id);
        if let Some(slot) = slot {
            if let Some(mut process) = slot.lock().await.take() {
                let _ = process.child.kill().await;
            }
        }
    }
}
impl Process {
    fn start(config: &Path, bytes: &[u8], release: [u8; 32]) -> AppResult<Self> {
        let directory = tempfile::Builder::new()
            .prefix("worktool-worker-")
            .tempdir()
            .map_err(|_| "无法创建工作进程目录")?;
        let filename = if cfg!(windows) {
            "plugin-worker.exe"
        } else {
            "plugin-worker"
        };
        let binary = directory.path().join(filename);
        fs::write(&binary, bytes).map_err(|_| "无法写入已验证的工作进程")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o700))
                .map_err(|_| "无法设置工作进程权限")?;
        }
        let mut command = Command::new(&binary);
        command
            .arg(config)
            .current_dir(config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let mut child = command.spawn().map_err(|_| "无法启动工作进程")?;
        let input = child.stdin.take().ok_or("工作进程输入不可用")?;
        let output = BufReader::new(child.stdout.take().ok_or("工作进程输出不可用")?);
        Ok(Self {
            release,
            child,
            input,
            output,
            _executable: directory,
        })
    }
    async fn call(&mut self, request: &[u8]) -> std::io::Result<Response> {
        self.input.write_all(request).await?;
        self.input.write_all(b"\n").await?;
        self.input.flush().await?;
        let mut response = Vec::new();
        (&mut self.output)
            .take(MAX_MESSAGE + 1)
            .read_until(b'\n', &mut response)
            .await?;
        if response.len() as u64 > MAX_MESSAGE || response.last() != Some(&b'\n') {
            return Err(std::io::Error::other("invalid worker output frame"));
        }
        serde_json::from_slice(&response).map_err(std::io::Error::other)
    }
}

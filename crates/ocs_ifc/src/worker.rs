//! Windows desktop only. A single mapped product can keep IFClite busy long
//! after a batch-level cancellation. Isolate large dialog loads in a disposable
//! copy of this executable. No user paths, files or persistent caches are written.
use super::{
    prepared_loader::{self, Loaded, Mode},
    IfcLoadCancellation,
};
use bim_drawing_ifc::worker::WorkerModel;
use bincode::Options;
use std::{
    io::{self, BufReader, BufWriter, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{self, Command, Stdio},
    sync::OnceLock,
    thread,
    time::Duration,
};

const ARG: &str = "--ifc-prepare-stdio";
const MAGIC: &[u8; 8] = b"OCSIFC01";
const CREATE_NO_WINDOW: u32 = 0x08000000;
static EXE: OnceLock<PathBuf> = OnceLock::new();
type Reply = Result<(WorkerModel, Vec<(String, String)>), String>;
type Error = Box<dyn std::error::Error>;

/// Called before desktop startup. Never recursively launch a test binary or
/// another embedding application whose entry point does not support this mode.
pub fn init_desktop() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(ARG)) {
        if let Err(e) = serve(io::stdin().lock(), io::stdout().lock()) {
            eprintln!("IFC preparation: {e}");
            process::exit(1);
        }
        process::exit(0);
    }
    if let Ok(path) = std::env::current_exe() {
        let _ = EXE.set(path);
    }
}

pub(super) fn available(len: usize) -> bool {
    len >= 16 * 1024 * 1024 && EXE.get().is_some()
}

fn serve(input: impl Read, output: impl Write) -> Result<(), Error> {
    let mut input = BufReader::new(input);
    let (label, len): (String, u64) = bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(65536)
        .deserialize_from(&mut input)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(usize::try_from(len)?)?;
    input.take(len).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != len {
        return Err("Incomplete IFC input".into());
    }
    let reply: Reply = prepared_loader::prepare(&bytes, &label, Mode::Continuity(None))
        .map(|(model, diagnostics)| (model.into(), diagnostics));
    drop(bytes);
    let mut out = BufWriter::with_capacity(256 * 1024, output);
    out.write_all(MAGIC)?;
    bincode::serialize_into(&mut out, &reply)?;
    out.flush()?;
    Ok(())
}

fn send(mut pipe: impl Write, label: &str, bytes: &[u8]) -> Result<(), Error> {
    bincode::serialize_into(&mut pipe, &(label, bytes.len() as u64))?;
    pipe.write_all(bytes)?;
    Ok(())
}

fn receive(pipe: impl Read) -> Result<Reply, Error> {
    let mut input = BufReader::with_capacity(256 * 1024, pipe);
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    if &header != MAGIC {
        return Err("Unexpected IFC worker response".into());
    }
    Ok(bincode::deserialize_from(input)?)
}

pub(super) fn prepare(
    bytes: &[u8],
    label: &str,
    cancel: &IfcLoadCancellation,
) -> Result<Loaded, String> {
    let cancelled = "IFC preparation cancelled";
    if cancel.is_cancelled() {
        return Err(cancelled.into());
    }
    let mut child = Command::new(EXE.get().ok_or("Missing IFC worker")?)
        .arg(ARG)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("Cannot start IFC worker: {e}"))?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Cannot reach the IFC worker".into());
    };
    // A pipe operation may block while the parser is busy. Watch the owned
    // process handle independently of both pipes, off the UI thread.
    thread::scope(|scope| {
        let watch = scope.spawn(move || loop {
            if cancel.is_cancelled() {
                let _ = child.kill();
                return child.wait();
            }
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => thread::sleep(Duration::from_millis(15)),
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err);
                }
            }
        });
        let result = send(input, label, bytes).and_then(|_| receive(output));
        let status = watch
            .join()
            .map_err(|_| "IFC worker monitor failed")?
            .map_err(|e| e.to_string())?;
        if cancel.is_cancelled() {
            return Err(cancelled.into());
        }
        if !status.success() {
            return Err(format!("IFC worker exited with {status}"));
        }
        let (model, diagnostics) = result.map_err(|e| format!("IFC worker: {e}"))??;
        Ok((model.into_prepared().map_err(|e| e.message)?, diagnostics))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ifc_worker_preserves_model_and_rejects_partial_messages() {
        let mut request = Vec::new();
        send(&mut request, "walls", crate::TWO_WALLS_FIXTURE).unwrap();
        let mut response = Vec::new();
        serve(&request[..], &mut response).unwrap();
        let (model, _) = receive(&response[..]).unwrap().unwrap();
        let model = model.into_prepared().unwrap();
        assert_eq!(
            model.source_revision(),
            bim_drawing_ifc::ifc_source_revision(crate::TWO_WALLS_FIXTURE)
        );
        assert_eq!(model.objects().len(), 2);
        response.pop();
        assert!(receive(&response[..]).is_err());
        request.pop();
        assert!(serve(&request[..], io::sink()).is_err());
    }
}

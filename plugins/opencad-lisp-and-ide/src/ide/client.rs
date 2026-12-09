use std::io::{BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::ide::protocol::{
    port_file_path, read_bounded_line, IdeToPlugin, PluginToIde, MAX_IPC_LINE_BYTES,
};

#[derive(Clone)]
pub struct IdeClient {
    tx: Sender<IdeToPlugin>,
    connected: Arc<AtomicBool>,
    paused_on_host_close: Arc<AtomicBool>,
}

impl IdeClient {
    pub fn new() -> (Self, Receiver<PluginToIde>) {
        let (req_tx, req_rx) = channel::<IdeToPlugin>();
        let (resp_tx, resp_rx) = channel::<PluginToIde>();
        let connected = Arc::new(AtomicBool::new(false));
        let paused_on_host_close = Arc::new(AtomicBool::new(false));
        let connected_clone = Arc::clone(&connected);
        let paused_clone = Arc::clone(&paused_on_host_close);

        thread::spawn(move || {
            let mut pending_req: Option<IdeToPlugin> = None;
            'outer: loop {
                if paused_clone.load(Ordering::Acquire) {
                    match req_rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(req) => {
                            if !matches!(req, IdeToPlugin::Ping) {
                                pending_req = Some(req);
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break 'outer,
                    }
                    continue;
                }
                // Try reading port file: `port` and the server's token, one per line.
                let server = std::fs::read_to_string(port_file_path()).ok().and_then(|s| {
                    let mut lines = s.lines();
                    let port = lines.next()?.trim().parse::<u16>().ok()?;
                    Some((port, lines.next()?.trim().to_string()))
                });

                if let Some((port, token)) = server {
                    let addr = SocketAddr::from(([127, 0, 0, 1], port));
                    if let Ok(mut stream) =
                        TcpStream::connect_timeout(&addr, Duration::from_millis(500))
                    {
                        let _ = stream.set_nodelay(true);
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        if stream.write_all(format!("{token}\n").as_bytes()).is_err()
                            || stream.flush().is_err()
                        {
                            thread::sleep(Duration::from_millis(1500));
                            continue;
                        }
                        connected_clone.store(true, Ordering::Release);
                        let _ = resp_tx.send(PluginToIde::ConsoleOutput {
                            text: format!(
                                "[IDE] Connected to OpenCAD Studio plugin on port {port}.\n"
                            ),
                            is_error: false,
                        });

                        let read_stream = match stream.try_clone() {
                            Ok(s) => s,
                            Err(_) => {
                                connected_clone.store(false, Ordering::Release);
                                thread::sleep(Duration::from_millis(1000));
                                continue;
                            }
                        };

                        let alive = Arc::new(AtomicBool::new(true));
                        let alive_reader = Arc::clone(&alive);
                        let paused_reader = Arc::clone(&paused_clone);
                        let resp_tx_clone = resp_tx.clone();
                        let connected_reader = Arc::clone(&connected_clone);

                        let reader_handle = thread::spawn(move || {
                            let mut reader = BufReader::new(read_stream);
                            while let Ok(Some(line)) =
                                read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES)
                            {
                                if let Ok(msg) = serde_json::from_str::<PluginToIde>(&line) {
                                    let is_closing = matches!(msg, PluginToIde::HostClosing);
                                    if is_closing {
                                        paused_reader.store(true, Ordering::Release);
                                    }
                                    if resp_tx_clone.send(msg).is_err() || is_closing {
                                        break;
                                    }
                                }
                            }
                            alive_reader.store(false, Ordering::Release);
                            connected_reader.store(false, Ordering::Release);
                        });

                        // Writer loop handling outgoing requests; wakes every 100ms to notice disconnects.
                        loop {
                            if !alive.load(Ordering::Acquire) {
                                break;
                            }
                            let req = if let Some(req) = pending_req.take() {
                                req
                            } else {
                                match req_rx.recv_timeout(Duration::from_millis(100)) {
                                    Ok(req) => req,
                                    Err(RecvTimeoutError::Timeout) => continue,
                                    Err(RecvTimeoutError::Disconnected) => {
                                        let _ = stream.shutdown(std::net::Shutdown::Both);
                                        let _ = reader_handle.join();
                                        break 'outer;
                                    }
                                }
                            };
                            let Ok(json) = serde_json::to_string(&req) else { continue };
                            let line = format!("{json}\n");
                            if stream.write_all(line.as_bytes()).is_err() || stream.flush().is_err()
                            {
                                if !matches!(req, IdeToPlugin::Ping) {
                                    pending_req = Some(req);
                                }
                                alive.store(false, Ordering::Release);
                                break;
                            }
                        }

                        connected_clone.store(false, Ordering::Release);
                        let _ = stream.shutdown(std::net::Shutdown::Both);
                        let _ = reader_handle.join();
                    }
                }

                connected_clone.store(false, Ordering::Release);
                if paused_clone.load(Ordering::Acquire) {
                    continue;
                }
                thread::sleep(Duration::from_millis(1500));
            }
        });

        (
            Self {
                tx: req_tx,
                connected,
                paused_on_host_close,
            },
            resp_rx,
        )
    }

    pub fn resume_reconnect(&self) {
        self.paused_on_host_close.store(false, Ordering::Release);
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn send(&self, req: IdeToPlugin) {
        let _ = self.tx.send(req);
    }
}

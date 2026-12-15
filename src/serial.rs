use crate::config;
use anyhow::{Context, Result};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, WriteHalf};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_serial::{SerialPortBuilderExt, SerialStream};
use tokio_util::sync::CancellationToken;

pub struct SerialConnection {
    rx_loop_handle: JoinHandle<()>,
    speed: Arc<AtomicU8>,
    tach: Arc<AtomicU64>,
    tx: Mutex<WriteHalf<SerialStream>>,
}

impl SerialConnection {
    pub async fn new(config: config::SerialConfig, token: CancellationToken) -> Result<Self> {
        let serial = tokio_serial::new(config.port, config.baudrate)
            .timeout(config.timeout)
            .open_native_async()
            .context("When opening serial port")?;

        let speed = Arc::new(AtomicU8::new(0));
        let tach = Arc::new(AtomicU64::new(0));
        let loop_tach = tach.clone();

        let (serial_rx, serial_tx) = tokio::io::split(serial);

        let rx_loop_handle = tokio::spawn(async move {
            let reader = BufReader::new(serial_rx);
            let mut lines = reader.lines();

            loop {
                tokio::select! {
                    _ = token.cancelled() => break,
                    result = lines.next_line() => {
                        match result {
                            Ok(Some(line)) => {
                                let speed = match line.parse::<u64>() {
                                    Ok(speed) => speed,
                                    Err(e) => {
                                        eprintln!("Could not parse speed: {} (line: {:?})", e, line);
                                        continue;
                                    }
                                };
                                loop_tach.store(speed, Ordering::Relaxed);
                            }
                            Err(e) => {
                                eprintln!("Could not read from serial: {}", e);
                                continue;
                            }
                            _ => todo!(),
                        }
                    }
                }
            }
        });

        Ok(Self {
            rx_loop_handle,
            speed,
            tach,
            tx: Mutex::new(serial_tx),
        })
    }

    pub async fn set_speed(&self, speed: u8) -> Result<()> {
        let command = format!("{}\n", speed);
        let mut serial = self.tx.lock().await;
        self.speed.store(speed, Ordering::Relaxed);
        serial
            .write_all(command.as_bytes())
            .await
            .context("When writing speed to serial")?;
        serial.flush().await.context("When flushing serial")?;
        Ok(())
    }

    pub fn get_speed(&self) -> (u8, u64) {
        (
            self.speed.load(Ordering::Relaxed),
            self.tach.load(Ordering::Relaxed),
        )
    }
}

impl Drop for SerialConnection {
    fn drop(&mut self) {
        // TODO: Shutdown thread more gracefully
        self.rx_loop_handle.abort();
    }
}

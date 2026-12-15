use anyhow::{Context, Result};
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{QueueableCommand, cursor, terminal};
use nvml_wrapper::bitmasks::device::ThrottleReasons;
use rgb::RGB8;
use std::sync::atomic::Ordering;
use std::{io::Write, sync::Arc};
use tokio::signal;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use types::Temperature;

use textplots::{Chart, ColorPlot, Plot, Shape};

mod config;
mod controller;
mod gpu;
mod serial;
mod types;

#[tokio::main]
async fn main() -> Result<()> {
    let config = config::read_config().await?;

    let token = CancellationToken::new();

    let gpu = Arc::new(
        gpu::GPU::new(config.gpu.clone(), token.clone()).context("When initializing GPU")?,
    );

    let controller = controller::FanController::new(config.clone(), token.clone(), gpu.clone())
        .await
        .context("When initializing controller")?;
    let controller = Arc::new(controller);

    let loop_token = token.clone();
    let loop_controller = controller.clone();
    let output_loop: JoinHandle<Result<(), anyhow::Error>> = tokio::spawn(async move {
        let mut stdout = std::io::stdout();
        stdout
            .queue(EnterAlternateScreen)
            .context("When entering alternate screen")?;

        let mut gpu_history: Vec<Temperature> =
            vec![config.controller.temp_target; config.display.history_length as usize];
        let history_max_x = gpu_history.len() as f32 - 1.0;

        while !loop_token.is_cancelled() {
            let dimensions = terminal::size().context("When getting terminal size")?;

            stdout
                .queue(cursor::MoveTo(0, 1))
                .context("When moving cursor")?;
            stdout
                .queue(terminal::Clear(terminal::ClearType::All))
                .context("When clearing screen")?;

            let (speed, tach) = loop_controller.get_speed();
            let temp = gpu.get_temperature();

            if temp != u32::MAX {
                gpu_history.push(temp);
                gpu_history.remove(0);
            }

            if dimensions.0 >= 32 && dimensions.1 >= 2 {
                let target = loop_controller.tach_target.load(Ordering::Relaxed) as f32;
                let _fan_plot = Chart::new(
                    (dimensions.0 as u32 - 10) * 2,
                    ((dimensions.1 as f64 - 10.0) * 0.6) as u32 * 4,
                    0.0,
                    u8::MAX as f32,
                )
                .lineplot(&Shape::Lines(
                    &loop_controller
                        .tach_speeds
                        .iter()
                        .enumerate()
                        .map(|(i, speed)| (i as f32, speed.load(Ordering::Relaxed) as f32))
                        .collect::<Vec<_>>(),
                ))
                .linecolorplot(
                    &Shape::Lines(&[(speed as f32, 0.0), (speed as f32, tach as f32)]),
                    RGB8 { r: 255, g: 0, b: 0 },
                )
                .linecolorplot(
                    &Shape::Lines(&[(0.0, target), (u8::MAX as f32, target)]),
                    RGB8 {
                        r: 0,
                        g: 255,
                        b: 255,
                    },
                )
                .display();

                let temp_limit = loop_controller.temp_limit.load(Ordering::Relaxed) as f32;
                let _gpu_plot = Chart::new(
                    (dimensions.0 as u32 - 10) * 2,
                    ((dimensions.1 as f64 - 10.0) * 0.3) as u32 * 4,
                    0.0,
                    history_max_x,
                )
                .linecolorplot(
                    &Shape::Lines(&[
                        (
                            0.0,
                            temp_limit * config.controller.full_speed_threshold as f32,
                        ),
                        (
                            history_max_x,
                            temp_limit * config.controller.full_speed_threshold as f32,
                        ),
                    ]),
                    RGB8 {
                        r: 255,
                        g: 128,
                        b: 0,
                    },
                )
                .linecolorplot(
                    &Shape::Lines(&[(0.0, temp_limit), (history_max_x, temp_limit)]),
                    RGB8 { r: 255, g: 0, b: 0 },
                )
                .linecolorplot(
                    &Shape::Lines(&[
                        (0.0, config.controller.temp_target as f32),
                        (history_max_x, config.controller.temp_target as f32),
                    ]),
                    RGB8 {
                        r: 0,
                        g: 255,
                        b: 255,
                    },
                )
                .lineplot(&Shape::Lines(
                    &gpu_history
                        .iter()
                        .enumerate()
                        .map(|(i, temp)| (i as f32, *temp as f32))
                        .collect::<Vec<_>>(),
                ))
                .display();
            }

            stdout
                .write(format!("{} °C", temp).as_bytes())
                .context("When displaying temperature")?;

            let reasons = [
                ("GPU_IDLE", ThrottleReasons::GPU_IDLE),
                (
                    "APPLICATIONS_CLOCKS_SETTING",
                    ThrottleReasons::APPLICATIONS_CLOCKS_SETTING,
                ),
                ("SW_POWER_CAP", ThrottleReasons::SW_POWER_CAP),
                ("HW_SLOWDOWN", ThrottleReasons::HW_SLOWDOWN),
                ("SYNC_BOOST", ThrottleReasons::SYNC_BOOST),
                ("SW_THERMAL_SLOWDOWN", ThrottleReasons::SW_THERMAL_SLOWDOWN),
                ("HW_THERMAL_SLOWDOWN", ThrottleReasons::HW_THERMAL_SLOWDOWN),
                (
                    "HW_POWER_BRAKE_SLOWDOWN",
                    ThrottleReasons::HW_POWER_BRAKE_SLOWDOWN,
                ),
                (
                    "DISPLAY_CLOCK_SETTING",
                    ThrottleReasons::DISPLAY_CLOCK_SETTING,
                ),
            ];

            let current_reasons = gpu.get_throttle_reasons();
            for (name, reason) in reasons {
                if current_reasons.contains(reason) {
                    stdout
                        .write(format!("\t{}", name).as_bytes())
                        .context("When displaying throttle reasons")?;
                }
            }

            stdout.flush().context("When flushing stdout")?;

            tokio::time::sleep(config.display.refresh_rate).await;
        }
        Ok(())
    });

    let result = tokio::select! {
        _ = signal::ctrl_c() => {
            eprintln!("SIGINT received");
            Ok(())
        }
        _ = output_loop => {
            eprintln!("Output loop finished");
            Ok(())
        }
        r = controller.get_error() => {
            eprintln!("Controller exited");
            r
        }
    };

    let mut stdout = std::io::stdout();
    stdout.queue(LeaveAlternateScreen).unwrap();
    stdout.flush().unwrap();

    eprintln!("Shutting down...");
    token.cancel();

    result
}

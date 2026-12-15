use anyhow::Context;
use anyhow::Result;
use nvml_wrapper::bitmasks::device::ThrottleReasons;
use std::array;
use std::cmp::{max, min};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::config;
use crate::gpu::GPU;
use crate::serial;
use crate::serial::SerialConnection;
use crate::types::{AtomicTach, AtomicTemperature, Tach};

pub struct FanController {
    pub serial: Arc<SerialConnection>,
    pub tach_speeds: Arc<[AtomicTach; 256]>,
    pub tach_target: Arc<AtomicTach>,
    pub temp_limit: Arc<AtomicTemperature>,

    join_handle: Mutex<Option<JoinHandle<Result<()>>>>,
}

impl FanController {
    pub async fn new(
        config: config::Config,
        token: CancellationToken,
        gpu: Arc<GPU>,
    ) -> Result<Self> {
        let serial = serial::SerialConnection::new(config.serial.clone(), token.clone())
            .await
            .context("When initializing serial connection")?;
        let serial = Arc::new(serial);
        let serial_shared = serial.clone();

        let controller_config = config.controller.clone();

        let tach_vals = Arc::new(array::from_fn(|_| AtomicTach::new(0)));
        let tach_vals_shared = tach_vals.clone();

        let mut temp_limit_current = controller_config.temp_limit_initial;
        let temp_limit = Arc::new(AtomicTemperature::new(temp_limit_current));
        let temp_limit_shared = temp_limit.clone();

        let tach_target = Arc::new(AtomicTach::new(0));
        let tach_target_shared = tach_target.clone();

        let join_handle = tokio::spawn(async move {
            let mut tach_vals_current = [0; 256];
            let scaling_cap = controller_config.scaling_cap as f64;
            let full_speed_threshold = controller_config.full_speed_threshold;
            let mut scalings = [1.0; 256];
            let temp_target = config.controller.temp_target;

            serial.set_speed(u8::MAX).await?;
            tokio::time::sleep(controller_config.calibration_duration).await;
            {
                let max_tach = serial.get_speed().1 as f64;

                for i in 0..256 {
                    tach_vals_current[i] = (i as f64 * max_tach / u8::MAX as f64) as u64;
                    tach_vals[i].store(tach_vals_current[i], Ordering::Relaxed);
                }
            }

            let mut last_speed = u8::MAX;
            while !token.is_cancelled() {
                tokio::time::sleep(controller_config.interval).await;

                let (speed, tach) = serial.get_speed();

                let saved = tach_vals[speed as usize].load(Ordering::Relaxed);
                let scaling = scalings[speed as usize];
                let next = (saved as f64) * (scaling - 1.0) / scaling + tach as f64 / scaling;
                tach_vals_current[speed as usize] = next.round() as u64;
                tach_vals[speed as usize]
                    .store(tach_vals_current[speed as usize], Ordering::Relaxed);
                if scaling < scaling_cap {
                    scalings[speed as usize] = scaling + 1.0;
                }

                let temp = gpu.get_temperature();
                let flags = gpu.get_throttle_reasons();

                let new_limit = if flags.contains(ThrottleReasons::HW_THERMAL_SLOWDOWN)
                    || flags.contains(ThrottleReasons::SW_THERMAL_SLOWDOWN)
                    || flags.contains(ThrottleReasons::HW_SLOWDOWN)
                {
                    min(temp_limit_current, temp)
                } else {
                    max(temp_limit_current, temp)
                };
                if temp_limit_current != new_limit {
                    temp_limit_current = new_limit;
                    temp_limit.store(new_limit, Ordering::Relaxed);
                }

                let max_tach = tach_vals_current
                    .iter()
                    .max()
                    .context("When calculating max tach value")?;

                let target = ((temp as f64 - temp_target as f64)
                    / (temp_limit_current as f64 * full_speed_threshold - temp_target as f64)
                    * *max_tach as f64) as Tach;
                tach_target.store(target, Ordering::Relaxed);

                let new_speed = tach_vals_current
                    .iter()
                    .enumerate()
                    .min_by_key(|&(_, &tach)| (target as i128 - tach as i128).abs())
                    .context("When calculating target speed")?
                    .0 as u8;

                serial
                    .set_speed(new_speed)
                    .await
                    .context("When setting fan speed")?;

                tokio::time::sleep(Duration::from_millis(
                    (tach as i128 - target as i128).abs() as u64
                ))
                .await;
            }

            Ok(())
        });

        Ok(Self {
            serial: serial_shared,
            tach_speeds: tach_vals_shared,
            temp_limit: temp_limit_shared,
            tach_target: tach_target_shared,
            join_handle: Mutex::new(Some(join_handle)),
        })
    }

    pub fn get_speed(&self) -> (u8, u64) {
        self.serial.get_speed()
    }

    pub async fn get_error(&self) -> Result<()> {
        self.join_handle
            .lock()
            .await
            .take()
            .context("When taking join handle")?
            .await
            .context("When joining with FanController thread")?
    }
}

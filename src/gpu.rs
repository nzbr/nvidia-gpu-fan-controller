use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

use anyhow::{Context, Result};
use nvml_wrapper::{
    Nvml, bitmasks::device::ThrottleReasons, enum_wrappers::device::TemperatureSensor,
};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::config;

pub struct GPU {
    temperature: Arc<AtomicU32>,
    throttle_reasons: Arc<AtomicU64>,
    join_handle: JoinHandle<()>,
}

impl GPU {
    pub fn new(config: config::GpuConfig, token: CancellationToken) -> Result<Self> {
        let temperature = Arc::new(AtomicU32::new(u32::MAX));
        let temperature_shared = temperature.clone();

        let throttle_reasons = Arc::new(AtomicU64::new(0));
        let throttle_reasons_shared = throttle_reasons.clone();

        let join_handle = tokio::spawn(async move {
            let nvml = Nvml::init().context("When intializing NVML").unwrap();

            let device = nvml
                .device_by_uuid(config.uuid)
                .context("When getting GPU by uuid")
                .unwrap();

            while !token.is_cancelled() {
                let new_temperature = device.temperature(TemperatureSensor::Gpu).unwrap();
                temperature.store(new_temperature, Ordering::Relaxed);
                let new_throttle_reasons = device.current_throttle_reasons().unwrap();
                throttle_reasons.store(new_throttle_reasons.bits(), Ordering::Relaxed);

                tokio::time::sleep(config.poll_interval).await;
            }
        });

        Ok(GPU {
            temperature: temperature_shared,
            throttle_reasons: throttle_reasons_shared,
            join_handle,
        })
    }

    pub fn get_temperature(&self) -> u32 {
        self.temperature.load(Ordering::Relaxed)
    }

    pub fn get_throttle_reasons(&self) -> ThrottleReasons {
        ThrottleReasons::from_bits_truncate(self.throttle_reasons.load(Ordering::Relaxed))
    }
}

impl Drop for GPU {
    fn drop(&mut self) {
        self.join_handle.abort();
    }
}

use std::fs;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_with::{DurationMilliSeconds, DurationSeconds, serde_as};

use crate::types::Temperature;

#[serde_as]
#[derive(Deserialize, Clone)]
pub struct Config {
    pub serial: SerialConfig,
    pub gpu: GpuConfig,
    pub controller: ControllerConfig,
    pub display: DisplayConfig,
}

#[serde_as]
#[derive(Deserialize, Clone)]
pub struct SerialConfig {
    pub port: String,
    pub baudrate: u32,
    #[serde_as(as = "DurationSeconds<u64>")]
    pub timeout: Duration,
}

#[serde_as]
#[derive(Deserialize, Clone)]
pub struct GpuConfig {
    pub uuid: String,
    #[serde_as(as = "DurationMilliSeconds<u64>")]
    pub poll_interval: Duration,
}

#[serde_as]
#[derive(Deserialize, Clone)]
pub struct ControllerConfig {
    pub temp_target: Temperature,
    pub temp_limit_initial: Temperature,
    pub scaling_cap: u32,
    pub full_speed_threshold: f64,
    #[serde_as(as = "DurationMilliSeconds<u64>")]
    pub interval: Duration,
    #[serde_as(as = "DurationSeconds<u64>")]
    pub calibration_duration: Duration,
}

#[serde_as]
#[derive(Deserialize, Clone)]
pub struct DisplayConfig {
    #[serde_as(as = "DurationMilliSeconds<u64>")]
    pub refresh_rate: Duration,
    pub history_length: u32,
}

pub async fn read_config() -> Result<Config> {
    let config_path = if fs::exists("./config.toml").context("When checking for config file")? {
        "./config.toml"
    } else {
        "/etc/gpu-fan-driver.toml"
    };

    let config_content = tokio::fs::read_to_string(config_path)
        .await
        .context("When reading config file")?;
    let config = toml::from_str(&config_content).context("When parsing config file")?;
    Ok(config)
}

use std::sync::{atomic::AtomicBool, Arc};

use anyhow::Result;
use luft_control::{
    config::Config, db::Db, http::run_server, sampler::spawn_sampler, sensor::Scd4xSensor,
};

fn main() -> Result<()> {
    let config = Config::from_env()?;
    let db = Db::open(&config.database_path)?;
    let sensor = Scd4xSensor::new(config.i2c_bus, config.i2c_address)?;
    let shutdown = Arc::new(AtomicBool::new(false));

    let _sampler = spawn_sampler(
        sensor,
        db.clone(),
        config.poll_interval,
        config.sensor_timeout,
        config.low_power,
        shutdown.clone(),
    );

    run_server(db, config.port, shutdown)
}

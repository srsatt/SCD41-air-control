use std::{
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Measurement {
    pub timestamp: i64,
    pub co2_ppm: u16,
    pub temperature_c: f64,
    pub humidity_percent: f64,
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path).context("open sqlite database")?;
        Self::from_connection(conn)
    }

    pub fn memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS measurements (
                timestamp INTEGER NOT NULL,
                co2_ppm INTEGER NOT NULL,
                temperature_c REAL NOT NULL,
                humidity_percent REAL NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_measurements_timestamp
                ON measurements(timestamp);
            ",
        )
        .context("init sqlite schema")?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn insert(&self, measurement: &Measurement) -> Result<()> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "
            INSERT INTO measurements(timestamp, co2_ppm, temperature_c, humidity_percent)
            VALUES (?1, ?2, ?3, ?4)
            ",
            params![
                measurement.timestamp,
                measurement.co2_ppm,
                measurement.temperature_c,
                measurement.humidity_percent
            ],
        )
        .context("insert measurement")?;
        Ok(())
    }

    pub fn current(&self) -> Result<Option<Measurement>> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = conn.prepare(
            "
            SELECT timestamp, co2_ppm, temperature_c, humidity_percent
            FROM measurements
            ORDER BY timestamp DESC, rowid DESC
            LIMIT 1
            ",
        )?;
        let mut rows = stmt.query([])?;
        Ok(rows.next()?.map(read_measurement).transpose()?)
    }

    pub fn write_history_ndjson<W: Write>(&self, from: i64, to: i64, mut writer: W) -> Result<()> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = conn.prepare(
            "
            SELECT timestamp, co2_ppm, temperature_c, humidity_percent
            FROM measurements
            WHERE timestamp >= ?1 AND timestamp <= ?2
            ORDER BY timestamp ASC, rowid ASC
            ",
        )?;
        let mut rows = stmt.query(params![from, to])?;
        while let Some(row) = rows.next()? {
            let measurement = read_measurement(row)?;
            serde_json::to_writer(&mut writer, &measurement)?;
            writer.write_all(b"\n")?;
        }
        Ok(())
    }
}

fn read_measurement(row: &rusqlite::Row<'_>) -> rusqlite::Result<Measurement> {
    Ok(Measurement {
        timestamp: row.get(0)?,
        co2_ppm: row.get(1)?,
        temperature_c: row.get(2)?,
        humidity_percent: row.get(3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_current_and_streams_history() {
        let db = Db::memory().unwrap();
        db.insert(&Measurement {
            timestamp: 10,
            co2_ppm: 700,
            temperature_c: 21.5,
            humidity_percent: 45.0,
        })
        .unwrap();
        db.insert(&Measurement {
            timestamp: 20,
            co2_ppm: 800,
            temperature_c: 22.0,
            humidity_percent: 46.0,
        })
        .unwrap();

        assert_eq!(db.current().unwrap().unwrap().co2_ppm, 800);

        let mut body = Vec::new();
        db.write_history_ndjson(9, 10, &mut body).unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains("\"timestamp\":10"));
        assert!(!body.contains("\"timestamp\":20"));
    }
}

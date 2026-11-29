//! Pure-Rust NOAA solar sunrise/sunset calculator for `SunriseOffset` and `SunsetOffset` triggers.

use std::f64::consts::PI;

use chrono::{Datelike, NaiveDate};

/// Approximate local solar sunrise and sunset times in minutes from UTC midnight (0..1440).
/// Returns `None` for polar day/night where the sun does not cross the horizon.
pub fn sunrise_sunset_utc_minutes(
    date: NaiveDate,
    lat_deg: f64,
    lon_deg: f64,
) -> Option<(f64, f64)> {
    let day_of_year = date.ordinal() as f64;
    // Fractional year in radians (NOAA approximation)
    let gamma = 2.0 * PI / 365.0 * (day_of_year - 1.0);

    // Equation of time (minutes)
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());

    // Solar declination angle (radians)
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();

    let lat_rad = lat_deg.to_radians();
    // Official zenith for sunrise/sunset = 90.833 degrees (atmospheric refraction)
    let zenith_rad = 90.833_f64.to_radians();

    let cos_ha = (zenith_rad.cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }

    let ha_deg = cos_ha.acos().to_degrees();
    let sunrise_utc = 720.0 - 4.0 * (lon_deg + ha_deg) - eqtime;
    let sunset_utc = 720.0 - 4.0 * (lon_deg - ha_deg) - eqtime;

    Some((
        sunrise_utc.rem_euclid(1440.0),
        sunset_utc.rem_euclid(1440.0),
    ))
}

/// Computes local minute-of-day (0..1440) for sunrise and sunset given a fixed UTC offset in minutes.
pub fn sunrise_sunset_local_minutes(
    date: NaiveDate,
    lat_deg: f64,
    lon_deg: f64,
    tz_offset_mins: i32,
) -> Option<(u16, u16)> {
    let (sr_utc, ss_utc) = sunrise_sunset_utc_minutes(date, lat_deg, lon_deg)?;
    let sr_local = (sr_utc + tz_offset_mins as f64).rem_euclid(1440.0).round() as u16 % 1440;
    let ss_local = (ss_utc + tz_offset_mins as f64).rem_euclid(1440.0).round() as u16 % 1440;
    Some((sr_local, ss_local))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_reasonable_sydney_sunrise_and_sunset() {
        // Sydney (-33.8688, 151.2093), AEST (+10h = +600m) in late November (summer)
        // Expected sunrise ~05:40 local (340m), sunset ~19:50 local (1190m)
        let date = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let (sr, ss) = sunrise_sunset_local_minutes(date, -33.8688, 151.2093, 600).unwrap();
        assert!((270..=360).contains(&sr), "unexpected sunrise minute: {sr}");
        assert!(
            (1100..=1230).contains(&ss),
            "unexpected sunset minute: {ss}"
        );
    }
}

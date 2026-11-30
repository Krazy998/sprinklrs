use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use tracing::info;

/// Weather guards and Open-Meteo ETo scaling configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherPolicy {
    pub enabled: bool,
    pub latitude: f64,
    pub longitude: f64,
    /// Baseline daily reference evapotranspiration (mm/day) representing 100% watering.
    pub baseline_eto_mm: f64,
    /// Skip scheduled runs if forecasted precipitation over 24h exceeds this threshold (mm).
    pub pre_rain_skip_mm: f64,
    /// Freeze guard cutoff in °C.
    pub freeze_guard_c: f64,
    /// High wind guard cutoff in km/h.
    pub wind_guard_kph: f64,
    /// Heatwave threshold in °C above which watering gets an extra boost.
    pub heatwave_temp_c: f64,
    /// Additional watering percentage boost applied during a heatwave (e.g. +20%).
    pub heatwave_boost_pct: u16,
    /// Minimum and maximum ETo scaling percentage bounds.
    pub min_scale_pct: u16,
    pub max_scale_pct: u16,
}

impl Default for WeatherPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            latitude: -33.8688,
            longitude: 151.2093,
            baseline_eto_mm: 4.5,
            pre_rain_skip_mm: 5.0,
            freeze_guard_c: 2.0,
            wind_guard_kph: 30.0,
            heatwave_temp_c: 35.0,
            heatwave_boost_pct: 20,
            min_scale_pct: 0,
            max_scale_pct: 150,
        }
    }
}

/// Weather inputs for a single day or live observation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WeatherObservation {
    pub eto_mm: f64,
    pub forecast_rain_24h_mm: f64,
    pub temp_c: f64,
    pub temp_max_c: f64,
    pub wind_kph: f64,
}

/// One day of forecasted weather from Open-Meteo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherDayForecast {
    pub date: NaiveDate,
    pub eto_mm: f64,
    pub rain_mm: f64,
    pub temp_max_c: f64,
    pub temp_min_c: f64,
    pub wind_max_kph: f64,
}

/// Cached 7-day + current weather snapshot fetched from Open-Meteo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSnapshot {
    pub fetched_at: DateTime<Utc>,
    pub current_temp_c: f64,
    pub current_wind_kph: f64,
    pub current_rain_mm: f64,
    pub today_decision: WeatherDecision,
    pub daily: Vec<WeatherDayForecast>,
}

/// Decision produced by the predictive weather engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WeatherDecision {
    RunScaled { scale_pct: u16 },
    SkipPreRain,
    SkipFreeze,
    SkipHighWind,
}

impl WeatherDecision {
    pub fn scale_pct(&self) -> u16 {
        match self {
            Self::RunScaled { scale_pct } => *scale_pct,
            Self::SkipPreRain | Self::SkipFreeze | Self::SkipHighWind => 0,
        }
    }

    pub fn skip_reason(&self) -> Option<&'static str> {
        match self {
            Self::RunScaled { .. } => None,
            Self::SkipPreRain => Some("Pre-rain forecast skip"),
            Self::SkipFreeze => Some("Freeze guard active"),
            Self::SkipHighWind => Some("High wind guard active"),
        }
    }
}

impl Default for WeatherDecision {
    fn default() -> Self {
        Self::RunScaled { scale_pct: 100 }
    }
}

/// Evaluates weather guards (freeze, wind, pre-rain, heatwave boost) and computes local ETo scaling %.
pub fn evaluate_weather(policy: &WeatherPolicy, obs: WeatherObservation) -> WeatherDecision {
    if !policy.enabled {
        return WeatherDecision::RunScaled { scale_pct: 100 };
    }
    if obs.temp_c <= policy.freeze_guard_c {
        return WeatherDecision::SkipFreeze;
    }
    if obs.wind_kph >= policy.wind_guard_kph {
        return WeatherDecision::SkipHighWind;
    }
    if obs.forecast_rain_24h_mm >= policy.pre_rain_skip_mm {
        return WeatherDecision::SkipPreRain;
    }

    let mut raw_pct = if policy.baseline_eto_mm > 0.0 {
        ((obs.eto_mm / policy.baseline_eto_mm) * 100.0).round() as i32
    } else {
        100
    };

    if obs.temp_max_c >= policy.heatwave_temp_c {
        raw_pct += policy.heatwave_boost_pct as i32;
    }

    let clamped = raw_pct.clamp(policy.min_scale_pct as i32, policy.max_scale_pct as i32) as u16;
    WeatherDecision::RunScaled { scale_pct: clamped }
}

#[derive(Debug, thiserror::Error)]
pub enum WeatherError {
    #[error("HTTP request to Open-Meteo failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Open-Meteo returned invalid or empty daily payload")]
    InvalidPayload,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoResponse {
    current: Option<OpenMeteoCurrent>,
    daily: Option<OpenMeteoDaily>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoCurrent {
    temperature_2m: Option<f64>,
    wind_speed_10m: Option<f64>,
    precipitation: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoDaily {
    time: Vec<String>,
    et0_fao_evapotranspiration: Vec<Option<f64>>,
    precipitation_sum: Vec<Option<f64>>,
    temperature_2m_max: Vec<Option<f64>>,
    temperature_2m_min: Vec<Option<f64>>,
    wind_speed_10m_max: Vec<Option<f64>>,
}

/// Fetches a free 7-day weather & FAO-56 ETo forecast from Open-Meteo (no API key required).
/// Uses the configured IANA timezone (or Open-Meteo `auto` based on lat/lon) so daily buckets
/// align with the controller's local calendar days instead of UTC.
pub async fn fetch_open_meteo(
    policy: &WeatherPolicy,
    timezone: Option<&str>,
) -> Result<WeatherSnapshot, WeatherError> {
    let tz_param = timezone
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('/', "%2F"))
        .unwrap_or_else(|| "auto".to_string());
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.5}&longitude={:.5}\
         &current=temperature_2m,wind_speed_10m,precipitation\
         &daily=et0_fao_evapotranspiration,precipitation_sum,temperature_2m_max,temperature_2m_min,wind_speed_10m_max\
         &forecast_days=7&timezone={tz_param}",
        policy.latitude, policy.longitude
    );

    let client = reqwest::Client::builder()
        .user_agent("sprinklrs/0.1 (Raspberry Pi Irrigation Controller)")
        .timeout(std::time::Duration::from_secs(15))
        .build()?;

    let resp: OpenMeteoResponse = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let daily_raw = resp.daily.ok_or(WeatherError::InvalidPayload)?;

    let mut daily = Vec::with_capacity(daily_raw.time.len());
    for i in 0..daily_raw.time.len() {
        let Ok(date) = NaiveDate::parse_from_str(&daily_raw.time[i], "%Y-%m-%d") else {
            continue;
        };
        daily.push(WeatherDayForecast {
            date,
            eto_mm: daily_raw
                .et0_fao_evapotranspiration
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(policy.baseline_eto_mm),
            rain_mm: daily_raw
                .precipitation_sum
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(0.0),
            temp_max_c: daily_raw
                .temperature_2m_max
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(20.0),
            temp_min_c: daily_raw
                .temperature_2m_min
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(10.0),
            wind_max_kph: daily_raw
                .wind_speed_10m_max
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(0.0),
        });
    }

    if daily.is_empty() {
        return Err(WeatherError::InvalidPayload);
    }

    let current = resp.current.unwrap_or(OpenMeteoCurrent {
        temperature_2m: Some(daily[0].temp_max_c),
        wind_speed_10m: Some(daily[0].wind_max_kph),
        precipitation: Some(0.0),
    });

    let current_temp_c = current.temperature_2m.unwrap_or(daily[0].temp_min_c);
    let current_wind_kph = current.wind_speed_10m.unwrap_or(0.0);
    let current_rain_mm = current.precipitation.unwrap_or(0.0);

    let today_decision = evaluate_weather(
        policy,
        WeatherObservation {
            eto_mm: daily[0].eto_mm,
            forecast_rain_24h_mm: daily[0].rain_mm,
            temp_c: current_temp_c.min(daily[0].temp_min_c),
            temp_max_c: daily[0].temp_max_c,
            wind_kph: current_wind_kph,
        },
    );

    info!(
        lat = policy.latitude,
        lon = policy.longitude,
        ?today_decision,
        days = daily.len(),
        "fetched Open-Meteo 7-day forecast"
    );

    Ok(WeatherSnapshot {
        fetched_at: Utc::now(),
        current_temp_c,
        current_wind_kph,
        current_rain_mm,
        today_decision,
        daily,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_by_eto_and_respects_all_guards() {
        let policy = WeatherPolicy::default();

        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 0.0,
                    temp_c: 22.0,
                    temp_max_c: 26.0,
                    wind_kph: 10.0,
                }
            ),
            WeatherDecision::RunScaled { scale_pct: 100 }
        );

        // Heatwave boost (+20% when temp_max_c >= 35°C)
        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 0.0,
                    temp_c: 28.0,
                    temp_max_c: 38.0,
                    wind_kph: 10.0,
                }
            ),
            WeatherDecision::RunScaled { scale_pct: 120 }
        );

        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 8.2,
                    temp_c: 18.0,
                    temp_max_c: 22.0,
                    wind_kph: 5.0,
                }
            ),
            WeatherDecision::SkipPreRain
        );

        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 0.0,
                    temp_c: 1.5,
                    temp_max_c: 12.0,
                    wind_kph: 5.0,
                }
            ),
            WeatherDecision::SkipFreeze
        );

        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 0.0,
                    temp_c: 20.0,
                    temp_max_c: 24.0,
                    wind_kph: 35.0,
                }
            ),
            WeatherDecision::SkipHighWind
        );
    }
}

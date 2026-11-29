use serde::{Deserialize, Serialize};

/// Weather guards and Open-Meteo ETo scaling configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherPolicy {
    pub latitude: f64,
    pub longitude: f64,
    /// Baseline daily reference evapotranspiration (mm/day) representing 100% watering.
    pub baseline_eto_mm: f64,
    /// Skip scheduled runs if forecasted precipitation over the next 24h exceeds this threshold (mm).
    pub pre_rain_skip_mm: f64,
    /// Freeze guard cutoff in °C.
    pub freeze_guard_c: f64,
    /// High wind guard cutoff in km/h.
    pub wind_guard_kph: f64,
    /// Minimum and maximum ETo scaling percentage bounds.
    pub min_scale_pct: u16,
    pub max_scale_pct: u16,
}

impl Default for WeatherPolicy {
    fn default() -> Self {
        Self {
            latitude: 0.0,
            longitude: 0.0,
            baseline_eto_mm: 4.5,
            pre_rain_skip_mm: 5.0,
            freeze_guard_c: 2.0,
            wind_guard_kph: 30.0,
            min_scale_pct: 0,
            max_scale_pct: 150,
        }
    }
}

/// Weather inputs parsed from Open-Meteo daily/hourly forecasts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WeatherObservation {
    pub eto_mm: f64,
    pub forecast_rain_24h_mm: f64,
    pub temp_c: f64,
    pub wind_kph: f64,
}

/// Decision produced by the predictive weather engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherDecision {
    RunScaled { scale_pct: u16 },
    SkipPreRain,
    SkipFreeze,
    SkipHighWind,
}

/// Evaluates weather guards and computes local ETo scaling percentage.
pub fn evaluate_weather(policy: &WeatherPolicy, obs: WeatherObservation) -> WeatherDecision {
    if obs.temp_c <= policy.freeze_guard_c {
        return WeatherDecision::SkipFreeze;
    }
    if obs.wind_kph >= policy.wind_guard_kph {
        return WeatherDecision::SkipHighWind;
    }
    if obs.forecast_rain_24h_mm >= policy.pre_rain_skip_mm {
        return WeatherDecision::SkipPreRain;
    }

    let raw_pct = if policy.baseline_eto_mm > 0.0 {
        ((obs.eto_mm / policy.baseline_eto_mm) * 100.0).round() as i32
    } else {
        100
    };
    let clamped = raw_pct.clamp(policy.min_scale_pct as i32, policy.max_scale_pct as i32) as u16;
    WeatherDecision::RunScaled { scale_pct: clamped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_by_eto_and_respects_guards() {
        let policy = WeatherPolicy::default();

        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 0.0,
                    temp_c: 22.0,
                    wind_kph: 10.0,
                }
            ),
            WeatherDecision::RunScaled { scale_pct: 100 }
        );

        assert_eq!(
            evaluate_weather(
                &policy,
                WeatherObservation {
                    eto_mm: 4.5,
                    forecast_rain_24h_mm: 8.2,
                    temp_c: 18.0,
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
                    wind_kph: 5.0,
                }
            ),
            WeatherDecision::SkipFreeze
        );
    }
}

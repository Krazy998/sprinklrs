export interface AuthStatus {
  setup_required: boolean;
  authenticated: boolean;
  username: string | null;
  dry_run: boolean;
}

export type ZoneRole = 'standard' | 'master_valve' | 'pump_start';

export interface ZoneConfig {
  id: number;
  name: string;
  enabled: boolean;
  role: ZoneRole;
  group_id: number;
  max_runtime_secs: number;
  master_on_offset_secs: number;
  master_off_offset_secs: number;
  ignore_weather: boolean;
  ignore_rain_sensor: boolean;
}

export type ScheduleCadence =
  | { type: 'weekly'; days_mask: number }
  | { type: 'interval'; interval_days: number; anchor_ymd: string }
  | { type: 'odd_days' }
  | { type: 'even_days' };

export type StartTrigger =
  | { type: 'fixed_time'; hour: number; minute: number }
  | { type: 'sunrise_offset'; offset_minutes: number }
  | { type: 'sunset_offset'; offset_minutes: number };

export interface CycleSoak {
  cycle_secs: number;
  soak_secs: number;
}

export interface ProgramStep {
  zone_id: number;
  duration_secs: number;
}

export interface Program {
  id: number;
  name: string;
  enabled: boolean;
  cadence: ScheduleCadence;
  start: StartTrigger;
  cycle_soak: CycleSoak | null;
  use_weather: boolean;
  steps: ProgramStep[];
}

export type WeatherDecision =
  | { type: 'run_scaled'; scale_pct: number }
  | { type: 'skip_pre_rain' }
  | { type: 'skip_freeze' }
  | { type: 'skip_high_wind' };

export interface QueueItemSnapshot {
  id: number;
  zone_id: number;
  zone_name: string;
  group_id: number;
  state: 'pending' | 'running' | 'soaking';
  remaining_secs: number;
  total_secs: number;
  soak_remaining_secs: number;
  manual: boolean;
  source: string;
}

export interface ControllerSnapshot {
  timestamp: string;
  version: string;
  dry_run: boolean;
  paused: boolean;
  rain_delay_until: string | null;
  active_zones: number[];
  queue: QueueItemSnapshot[];
  weather_scale_pct: number;
  weather_decision: WeatherDecision;
  rain_sensor_active: boolean;
  soil_wet: boolean;
  flow_rate_lpm: number;
  leak_alarm: boolean;
  last_safety_trip: string | null;
}

export interface ScheduledRunPreview {
  program_id: number;
  program_name: string;
  start_time_local: string;
  start_minute_of_day: number;
  total_duration_secs: number;
  scaled_duration_secs: number;
  skipped: boolean;
  skip_reason: string | null;
  zones: number[];
}

export interface DayPreview {
  date: string;
  weekday: string;
  eto_mm: number | null;
  rain_mm: number | null;
  temp_max_c: number | null;
  temp_min_c: number | null;
  wind_max_kph: number | null;
  weather_decision: WeatherDecision;
  scale_pct: number;
  runs: ScheduledRunPreview[];
}

export interface WeatherPolicy {
  enabled: boolean;
  latitude: number;
  longitude: number;
  baseline_eto_mm: number;
  pre_rain_skip_mm: number;
  freeze_guard_c: number;
  wind_guard_kph: number;
  heatwave_temp_c: number;
  heatwave_boost_pct: number;
  min_scale_pct: number;
  max_scale_pct: number;
}

export interface MqttSettings {
  enabled: boolean;
  host: string;
  port: number;
  username: string | null;
  password: string | null;
  discovery_prefix: string;
  base_topic: string;
  client_id: string;
}

export interface SensorSettings {
  rain_enabled: boolean;
  rain_gpio_pin: number;
  rain_active_low: boolean;
  rain_debounce_ms: number;
  soil_enabled: boolean;
  soil_gpio_pin: number;
  soil_active_low: boolean;
  soil_debounce_ms: number;
  flow_enabled: boolean;
  flow_gpio_pin: number;
  flow_pulses_per_liter: number;
  leak_threshold_lpm: number;
  burst_threshold_lpm: number;
}

export interface SystemSettings {
  timezone_offset_mins: number;
  default_quick_run_mins: number;
  weather: WeatherPolicy;
  mqtt: MqttSettings;
  sensors: SensorSettings;
}

export interface AnalyticsSummary {
  days: number;
  total_duration_secs: number;
  total_liters: number;
  total_runs: number;
  daily: { date: string; total_duration_secs: number; total_liters: number; runs: number }[];
  by_zone: { zone_id: number; zone_name: string; total_duration_secs: number; total_liters: number; runs: number }[];
  recent_runs: {
    id: number;
    zone_id: number;
    zone_name: string;
    started_at: string;
    ended_at: string;
    duration_secs: number;
    flow_liters: number;
    source: string;
  }[];
}

export interface ApiTokenRecord {
  id: number;
  name: string;
  prefix: string;
  created_at: string;
  last_used_at: string | null;
}

export interface UpdaterStatus {
  current_version: string;
  repo: string;
  token_configured: boolean;
  state:
    | { state: 'idle' }
    | { state: 'checking' }
    | { state: 'up_to_date'; current: string }
    | { state: 'available'; current: string; latest: string; html_url: string }
    | { state: 'downloading'; version: string }
    | { state: 'deferred_valves_active'; version: string }
    | { state: 'ready_to_restart'; version: string }
    | { state: 'failed'; reason: string };
}

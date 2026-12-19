export interface AuthStatus {
  setup_required: boolean;
  authenticated: boolean;
  username: string | null;
  dry_run: boolean;
}

export type ZoneRole = 'standard' | 'master_valve' | 'pump_start';
export type ZoneCategory = 'lawn' | 'drip' | 'garden' | 'veggies' | 'trees' | 'other';

export interface ZoneConfig {
  id: number;
  name: string;
  enabled: boolean;
  role: ZoneRole;
  category: ZoneCategory;
  group_id: number;
  max_runtime_secs: number;
  master_on_offset_secs: number;
  master_off_offset_secs: number;
  ignore_weather: boolean;
  ignore_rain_sensor: boolean;
  expected_flow_lpm: number | null;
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

export interface ProgramRepeat {
  count: number;
  interval_minutes: number;
}

export interface Program {
  id: number;
  name: string;
  enabled: boolean;
  cadence: ScheduleCadence;
  start: StartTrigger;
  extra_starts: StartTrigger[];
  repeat: ProgramRepeat | null;
  cycle_soak: CycleSoak | null;
  use_weather: boolean;
  steps: ProgramStep[];
}

export type WeatherDecision =
  | { type: 'run_scaled'; scale_pct: number }
  | { type: 'skip_pre_rain' }
  | { type: 'skip_recent_rain'; past_rain_mm_tenths: number }
  | { type: 'skip_freeze' }
  | { type: 'skip_high_wind' };

export interface NextScheduledRun {
  program_id: number;
  program_name: string;
  date: string;
  weekday: string;
  start_time_local: string;
  duration_secs: number;
  skipped: boolean;
  skip_reason: string | null;
  zones: number[];
}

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
  blackout_active: boolean;
  active_zones: number[];
  queue: QueueItemSnapshot[];
  weather_scale_pct: number;
  manual_water_scale_pct: number;
  weather_decision: WeatherDecision;
  past_rain_48h_mm: number;
  next_scheduled_run: NextScheduledRun | null;
  rain_sensor_enabled: boolean;
  rain_sensor_active: boolean;
  soil_sensor_enabled: boolean;
  soil_wet: boolean;
  flow_sensor_enabled: boolean;
  flow_rate_lpm: number;
  flow_total_pulses?: number;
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
  past_rain_48h_mm: number | null;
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
  recent_rain_skip_mm: number;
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
  use_tls: boolean;
  tls_ca_pem: string | null;
  tls_insecure_skip_verify: boolean;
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
  flow_anomaly_tolerance_pct: number;
}

export interface BlackoutWindow {
  enabled: boolean;
  start_hour: number;
  start_minute: number;
  end_hour: number;
  end_minute: number;
}

export type TlsMode = 'self_signed' | 'custom';

export interface TlsSettings {
  enabled: boolean;
  mode: TlsMode;
  custom_cert_pem: string | null;
  custom_key_pem: string | null;
}

export interface SystemSettings {
  num_boards: number;
  timezone: string | null;
  use_system_timezone: boolean;
  timezone_offset_mins: number;
  default_quick_run_mins: number;
  manual_water_scale_pct: number;
  blackout: BlackoutWindow;
  water_cost_per_kl: number;
  currency_symbol: string;
  weather: WeatherPolicy;
  mqtt: MqttSettings;
  sensors: SensorSettings;
  tls: TlsSettings;
}

export interface EventLogEntry {
  id: number;
  timestamp: string;
  level: string;
  category: string;
  message: string;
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

export interface ShiftRegisterPinInfo {
  signal: string;
  bcm_gpio: number;
  physical_pin: number | null;
  active_low: boolean;
  state: string;
  notes: string;
}

export interface BoardBitInfo {
  bit: number;
  zone_id: number;
  zone_name: string;
  active: boolean;
}

export interface ShiftRegisterBoardInfo {
  board_index: number;
  binary: string;
  hex: string;
  bits: BoardBitInfo[];
}

export interface SensorPinInfo {
  name: string;
  enabled: boolean;
  bcm_gpio: number;
  config: string;
  live_value: string;
}

export interface GpioDiagnostics {
  driver_mode: string;
  num_boards: number;
  total_zones: number;
  solenoid_stagger_ms: number;
  active_zones: number[];
  shift_register_pins: ShiftRegisterPinInfo[];
  boards: ShiftRegisterBoardInfo[];
  sensors: SensorPinInfo[];
}

export interface DateTimeInfo {
  utc_iso: string;
  local_formatted: string;
  timezone_offset_mins: number;
  timezone_label: string;
  process_uptime_secs: number;
  host_uptime_secs: number | null;
}

export interface SystemInfoResponse {
  version: string;
  hostname: string;
  os: string;
  arch: string;
  distro: string | null;
  device_model: string | null;
  cpu_temp_c: number | null;
  load_avg: [number, number, number] | null;
  memory_total_mb: number | null;
  memory_used_mb: number | null;
  process_rss_mb: number | null;
  db_path: string;
  db_size_kb: number | null;
  tls_active: boolean;
  mqtt_enabled: boolean;
  mqtt_connected: boolean;
  mqtt_last_error: string | null;
  weather_last_fetched: string | null;
  datetime: DateTimeInfo;
  gpio: GpioDiagnostics;
}

export interface ReleaseSummary {
  version: string;
  title: string;
  published_at: string | null;
  notes: string;
  html_url: string;
}

export interface UpdaterStatus {
  current_version: string;
  latest_version: string | null;
  latest_release: ReleaseSummary | null;
  rollback_available: boolean;
  rollback_version: string | null;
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

/**
 * sprinklrs-card — Native Zero-Config Home Assistant Lovelace Card
 * https://github.com/Krazy998/sprinklrs
 *
 * Point to your `sprinklrs Irrigation Controller` MQTT device (or leave blank
 * to auto-detect it) and all valves, telemetry sensors, quick-run duration,
 * pause, rain delay, skip, emergency all-off, and firmware entities map automatically.
 */

const CARD_VERSION = "0.1.5";

class SprinklrsCard extends HTMLElement {
  constructor() {
    super();
    this.attachShadow({ mode: "open" });
    this._config = {};
    this._hass = null;
    this._resolvedDeviceId = null;
    this._lastRenderKey = "";
  }

  static getConfigForm() {
    return {
      schema: [
        {
          name: "device_id",
          label: "sprinklrs Device (leave empty to auto-detect)",
          selector: {
            device: {
              integration: "mqtt",
            },
          },
        },
        {
          name: "title",
          label: "Card Title",
          selector: { text: {} },
        },
        {
          name: "columns",
          label: "Zone Columns (2 or 3)",
          selector: {
            number: { min: 1, max: 4, mode: "box" },
          },
        },
        {
          name: "show_unavailable_zones",
          label: "Show Unavailable Zones",
          selector: { boolean: {} },
        },
      ],
    };
  }

  static getStubConfig() {
    return {
      title: "Irrigation",
      columns: 2,
      show_unavailable_zones: false,
    };
  }

  setConfig(config) {
    this._config = {
      title: "Irrigation",
      columns: 2,
      show_unavailable_zones: false,
      ...config,
    };
    this._lastRenderKey = "";
    this._render();
  }

  set hass(hass) {
    this._hass = hass;
    this._render();
  }

  getCardSize() {
    return 5;
  }

  getGridOptions() {
    return {
      rows: 4,
      columns: 12,
      min_rows: 3,
      min_columns: 6,
    };
  }

  _findDevice(hass) {
    const devices = hass?.devices || {};
    if (this._config.device_id && devices[this._config.device_id]) {
      return devices[this._config.device_id];
    }
    // Auto-detect sprinklrs Irrigation Controller MQTT device
    return (
      Object.values(devices).find((d) => {
        const model = (d.model || "").toLowerCase();
        const name = (d.name_by_user || d.name || "").toLowerCase();
        const ids = JSON.stringify(d.identifiers || []).toLowerCase();
        return (
          ids.includes("sprinklrs") ||
          model.includes("ospi rust") ||
          name.includes("sprinklrs")
        );
      }) || null
    );
  }

  _collectEntities(hass, deviceId) {
    const entityReg = hass?.entities || {};
    const states = hass?.states || {};

    let eids = Object.values(entityReg)
      .filter((e) => e.device_id === deviceId && !e.disabled_by)
      .map((e) => e.entity_id);

    // Fallback if entity registry isn't populated on older HA builds
    if (eids.length === 0) {
      eids = Object.keys(states).filter((id) => id.includes("sprinklrs"));
    }

    const byDomain = (domain) =>
      eids
        .filter((id) => id.startsWith(`${domain}.`) && states[id])
        .map((id) => ({ id, stateObj: states[id], reg: entityReg[id] }));

    const match = (list, ...needles) =>
      list.find(({ id, stateObj }) => {
        const hay = `${id} ${stateObj.attributes?.friendly_name || ""}`.toLowerCase();
        return needles.some((n) => hay.includes(n));
      }) || null;

    const valves = byDomain("valve")
      .filter(
        (v) =>
          this._config.show_unavailable_zones ||
          v.stateObj.state !== "unavailable"
      )
      .sort((a, b) => {
        const na = a.stateObj.attributes?.friendly_name || a.id;
        const nb = b.stateObj.attributes?.friendly_name || b.id;
        return na.localeCompare(nb, undefined, { numeric: true });
      });

    const switches = byDomain("switch");
    const buttons = byDomain("button");
    const numbers = byDomain("number");
    const sensors = byDomain("sensor");
    const binaries = byDomain("binary_sensor");
    const updates = byDomain("update");

    return {
      valves,
      pauseSwitch: match(switches, "pause"),
      rainDelaySwitch: match(switches, "rain_delay", "rain delay"),
      emergencyBtn: match(buttons, "emergency", "all_off", "all-off"),
      skipBtn: match(buttons, "skip"),
      walkTestBtn: match(buttons, "walk_test", "walk-test", "walk test"),
      clearAlarmsBtn: match(buttons, "clear_alarms", "clear safety"),
      quickRunNum: match(numbers, "quick_run", "quick-run"),
      rainDelayHrsNum: match(numbers, "rain_delay_hours", "rain delay hours"),
      waterScaleNum: match(numbers, "water_scale", "water scale"),
      etoSensor: match(sensors, "weather_eto", "eto_scale", "weather scale"),
      flowSensor: match(sensors, "flow_rate", "flow"),
      totalWaterSensor: match(sensors, "total_water", "total water"),
      pastRainSensor: match(sensors, "past_rain", "previous 48h"),
      nextRunSensor: match(sensors, "next_run", "next scheduled"),
      lastTripSensor: match(sensors, "last_safety_trip", "last safety"),
      remainingSensor: match(sensors, "remaining"),
      rainBinary: match(binaries, "rain"),
      soilBinary: match(binaries, "soil"),
      leakBinary: match(binaries, "leak", "burst"),
      blackoutBinary: match(binaries, "blackout"),
      firmwareUpdate: updates[0] || null,
    };
  }

  _cleanZoneName(entity, deviceName) {
    let name = entity.stateObj.attributes?.friendly_name || entity.id;
    if (deviceName && name.toLowerCase().startsWith(deviceName.toLowerCase())) {
      name = name.slice(deviceName.length).trim();
    }
    return name || entity.id;
  }

  _fmtSecs(raw) {
    const s = Math.max(0, Math.floor(Number(raw) || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const rem = s % 60;
    if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
    return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
  }

  _call(domain, service, data) {
    if (!this._hass) return;
    this._hass.callService(domain, service, data);
  }

  _openMoreInfo(entityId) {
    if (!entityId) return;
    this.dispatchEvent(
      new CustomEvent("hass-more-info", {
        bubbles: true,
        composed: true,
        detail: { entityId },
      })
    );
  }

  _escapeHtml(str) {
    return String(str)
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;");
  }

  _render() {
    if (!this._hass || !this.shadowRoot) return;

    const device = this._findDevice(this._hass);
    if (!device) {
      this.shadowRoot.innerHTML = `
        <ha-card>
          <div style="padding:16px;font-size:14px;color:var(--secondary-text-color);">
            <strong>sprinklrs</strong> device not found yet. Enable MQTT Auto-Discovery in sprinklrs Settings or pick your device in the card editor.
          </div>
        </ha-card>
      `;
      return;
    }

    const deviceName = device.name_by_user || device.name || "sprinklrs Irrigation Controller";
    const map = this._collectEntities(this._hass, device.id);

    // Build lightweight state fingerprint so we avoid redundant DOM rebuilds
    const keyParts = [
      this._config.title,
      this._config.columns,
      device.id,
      ...map.valves.map((v) => `${v.id}:${v.stateObj.state}:${v.stateObj.attributes?.friendly_name}`),
      map.pauseSwitch?.stateObj.state,
      map.rainDelaySwitch?.stateObj.state,
      map.quickRunNum?.stateObj.state,
      map.waterScaleNum?.stateObj.state,
      map.etoSensor?.stateObj.state,
      map.flowSensor?.stateObj.state,
      map.totalWaterSensor?.stateObj.state,
      map.pastRainSensor?.stateObj.state,
      map.nextRunSensor?.stateObj.state,
      map.lastTripSensor?.stateObj.state,
      map.remainingSensor?.stateObj.state,
      map.rainBinary?.stateObj.state,
      map.soilBinary?.stateObj.state,
      map.leakBinary?.stateObj.state,
      map.blackoutBinary?.stateObj.state,
      map.firmwareUpdate?.stateObj.state,
      map.firmwareUpdate?.stateObj.attributes?.installed_version,
      map.firmwareUpdate?.stateObj.attributes?.latest_version,
    ];
    const renderKey = keyParts.join("|");
    if (renderKey === this._lastRenderKey) return;
    this._lastRenderKey = renderKey;

    const online = map.valves.some((v) => v.stateObj.state !== "unavailable") ||
      (map.etoSensor && map.etoSensor.stateObj.state !== "unavailable");

    const openValves = map.valves.filter((v) => v.stateObj.state === "open");
    const isPaused = map.pauseSwitch?.stateObj.state === "on";
    const isRainDelay = map.rainDelaySwitch?.stateObj.state === "on";
    const isBlackout = map.blackoutBinary?.stateObj.state === "on";
    const isLeak = map.leakBinary?.stateObj.state === "on";
    const lastTrip = map.lastTripSensor?.stateObj.state;
    const hasSafetyAlert = isLeak || (lastTrip && lastTrip !== "None" && lastTrip !== "unknown" && lastTrip !== "unavailable");
    const nextRun = map.nextRunSensor?.stateObj.state;
    const remainingSecs = Number(map.remainingSensor?.stateObj.state || 0);
    const quickMins = Math.round(Number(map.quickRunNum?.stateObj.state || 10));
    const quickMin = Number(map.quickRunNum?.stateObj.attributes?.min ?? 1);
    const quickMax = Number(map.quickRunNum?.stateObj.attributes?.max ?? 60);

    let subtitle = nextRun && nextRun !== "None scheduled" && nextRun !== "unknown" && nextRun !== "unavailable"
      ? `Next: ${nextRun}`
      : "Idle · Tap any zone to quick-run";
    if (!online) {
      subtitle = "Offline · Waiting for MQTT availability";
    } else if (isPaused) {
      subtitle = "Standby / Paused · Valves closed";
    } else if (openValves.length > 0) {
      const names = openValves.map((v) => this._cleanZoneName(v, deviceName)).join(", ");
      subtitle = remainingSecs > 0
        ? `${names} · ${this._fmtSecs(remainingSecs)} remaining`
        : `${names} · Running`;
    } else if (isRainDelay) {
      subtitle = "Rain Delay active · Scheduled runs paused";
    } else if (isBlackout) {
      subtitle = "Blackout window active · Scheduled starts blocked";
    }

    const etoVal = map.etoSensor?.stateObj.state;
    const waterScaleVal = map.waterScaleNum?.stateObj.state;
    const flowState = map.flowSensor?.stateObj.state;
    const flowDisabled = !flowState || flowState === "unavailable" || flowState === "unknown";
    const rainState = map.rainBinary?.stateObj.state;
    const rainDisabled = !rainState || rainState === "unavailable" || rainState === "unknown";
    const rainWet = rainState === "on";
    const fwInstalled = map.firmwareUpdate?.stateObj.attributes?.installed_version;
    const fwUpdateAvail = map.firmwareUpdate?.stateObj.state === "on";
    const cols = Math.max(1, Math.min(4, Number(this._config.columns) || 2));

    this.shadowRoot.innerHTML = `
      <style>
        :host {
          display: block;
          font-family: var(--paper-font-body1_-_font-family, inherit);
        }
        ha-card {
          padding: 14px 16px;
          background: var(--ha-card-background, var(--card-background-color, #1c1c1e));
          border-radius: var(--ha-card-border-radius, 12px);
          color: var(--primary-text-color);
          box-sizing: border-box;
        }
        .header {
          display: flex;
          align-items: center;
          justify-content: space-between;
          gap: 10px;
          padding-bottom: 12px;
          border-bottom: 1px solid var(--divider-color, rgba(128,128,128,0.2));
        }
        .title-group {
          display: flex;
          align-items: center;
          gap: 10px;
          min-width: 0;
        }
        .icon-badge {
          width: 38px;
          height: 38px;
          border-radius: 50%;
          display: flex;
          align-items: center;
          justify-content: center;
          flex-shrink: 0;
          background: ${openValves.length > 0 ? "rgba(var(--rgb-primary-color, 3, 169, 244), 0.18)" : "rgba(128, 128, 128, 0.14)"};
          color: ${openValves.length > 0 ? "var(--primary-color, #03a9f4)" : "var(--secondary-text-color)"};
        }
        .title-row {
          display: flex;
          align-items: center;
          gap: 8px;
        }
        .title {
          font-size: 15px;
          font-weight: 600;
          margin: 0;
        }
        .status-pill {
          display: inline-flex;
          align-items: center;
          gap: 5px;
          font-size: 11px;
          padding: 2px 8px;
          border-radius: 999px;
          border: 1px solid var(--divider-color, rgba(128,128,128,0.25));
          color: var(--secondary-text-color);
        }
        .dot {
          width: 7px;
          height: 7px;
          border-radius: 50%;
          background: ${online ? "var(--success-color, #4caf50)" : "var(--error-color, #f44336)"};
        }
        .subtitle {
          font-size: 12px;
          color: var(--secondary-text-color);
          margin-top: 2px;
          white-space: nowrap;
          overflow: hidden;
          text-overflow: ellipsis;
        }
        .stop-btn {
          border: 1px solid rgba(244, 67, 54, 0.45);
          background: rgba(244, 67, 54, 0.12);
          color: var(--error-color, #f44336);
          border-radius: 999px;
          padding: 6px 12px;
          font-size: 12px;
          font-weight: 600;
          cursor: pointer;
          display: inline-flex;
          align-items: center;
          gap: 5px;
          flex-shrink: 0;
        }
        .stop-btn:hover { background: rgba(244, 67, 54, 0.22); }
        .alert {
          margin-top: 10px;
          padding: 8px 12px;
          border-radius: 10px;
          background: rgba(244, 67, 54, 0.14);
          border: 1px solid rgba(244, 67, 54, 0.4);
          color: var(--error-color, #f44336);
          font-size: 12px;
          font-weight: 600;
        }
        .chips {
          display: flex;
          flex-wrap: wrap;
          gap: 8px;
          margin: 12px 0;
        }
        .chip {
          display: inline-flex;
          align-items: center;
          gap: 5px;
          font-size: 12px;
          padding: 4px 10px;
          border-radius: 999px;
          border: 1px solid var(--divider-color, rgba(128,128,128,0.22));
          background: rgba(128, 128, 128, 0.06);
          cursor: pointer;
          color: var(--primary-text-color);
        }
        .chip-label { color: var(--secondary-text-color); }
        .chip-val { font-weight: 600; font-variant-numeric: tabular-nums; }
        .chip.update-avail {
          border-color: var(--primary-color, #03a9f4);
          color: var(--primary-color, #03a9f4);
        }
        .grid {
          display: grid;
          grid-template-columns: repeat(${cols}, minmax(0, 1fr));
          gap: 10px;
        }
        @media (max-width: 440px) {
          .grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
        }
        .zone {
          border-radius: 12px;
          border: 1px solid var(--divider-color, rgba(128,128,128,0.22));
          background: rgba(128, 128, 128, 0.06);
          padding: 10px;
          text-align: left;
          cursor: pointer;
          display: flex;
          flex-direction: column;
          gap: 6px;
          transition: border-color 0.15s, background 0.15s;
          color: var(--primary-text-color);
        }
        .zone:hover { border-color: var(--primary-color, #03a9f4); }
        .zone.open {
          border-color: var(--primary-color, #03a9f4);
          background: rgba(var(--rgb-primary-color, 3, 169, 244), 0.12);
        }
        .zone-row {
          display: flex;
          align-items: center;
          gap: 9px;
          min-width: 0;
        }
        .zone-icon {
          width: 32px;
          height: 32px;
          border-radius: 50%;
          display: flex;
          align-items: center;
          justify-content: center;
          flex-shrink: 0;
          background: rgba(128, 128, 128, 0.14);
          color: var(--secondary-text-color);
        }
        .zone.open .zone-icon {
          background: var(--primary-color, #03a9f4);
          color: var(--text-primary-color, #fff);
        }
        .zone-meta { min-width: 0; flex: 1; }
        .zone-name {
          font-size: 13px;
          font-weight: 600;
          white-space: nowrap;
          overflow: hidden;
          text-overflow: ellipsis;
        }
        .zone-state {
          font-size: 12px;
          color: var(--secondary-text-color);
          font-variant-numeric: tabular-nums;
        }
        .zone.open .zone-state {
          color: var(--primary-color, #03a9f4);
          font-weight: 600;
        }
        .bar {
          height: 3px;
          width: 100%;
          border-radius: 999px;
          background: rgba(128, 128, 128, 0.2);
          overflow: hidden;
        }
        .bar-fill {
          height: 100%;
          width: 100%;
          background: var(--primary-color, #03a9f4);
          animation: pulse 2s ease-in-out infinite;
        }
        @keyframes pulse {
          0%, 100% { opacity: 0.65; }
          50% { opacity: 1; }
        }
        .footer {
          display: flex;
          flex-wrap: wrap;
          align-items: center;
          justify-content: space-between;
          gap: 10px;
          margin-top: 12px;
          padding-top: 12px;
          border-top: 1px solid var(--divider-color, rgba(128,128,128,0.2));
          font-size: 12px;
        }
        .slider-wrap {
          display: flex;
          align-items: center;
          gap: 8px;
          color: var(--secondary-text-color);
        }
        .slider-wrap input[type="range"] {
          width: 96px;
          accent-color: var(--primary-color, #03a9f4);
        }
        .slider-val {
          font-weight: 600;
          color: var(--primary-text-color);
          font-variant-numeric: tabular-nums;
          min-width: 44px;
        }
        .actions {
          display: flex;
          flex-wrap: wrap;
          gap: 6px;
        }
        .ctl-btn {
          border-radius: 8px;
          border: 1px solid var(--divider-color, rgba(128,128,128,0.28));
          background: rgba(128, 128, 128, 0.08);
          color: var(--primary-text-color);
          padding: 6px 10px;
          font-size: 12px;
          font-weight: 500;
          cursor: pointer;
        }
        .ctl-btn:hover { border-color: var(--primary-color, #03a9f4); }
        .ctl-btn.active-warn {
          border-color: var(--warning-color, #ff9800);
          background: rgba(255, 152, 0, 0.16);
          color: var(--warning-color, #ff9800);
          font-weight: 600;
        }
        .ctl-btn.active-pri {
          border-color: var(--primary-color, #03a9f4);
          background: rgba(var(--rgb-primary-color, 3, 169, 244), 0.16);
          color: var(--primary-color, #03a9f4);
          font-weight: 600;
        }
      </style>

      <ha-card>
        <div class="header">
          <div class="title-group">
            <div class="icon-badge">
              <ha-icon icon="mdi:sprinkler-variant"></ha-icon>
            </div>
            <div style="min-width:0;">
              <div class="title-row">
                <h2 class="title">${this._escapeHtml(this._config.title || deviceName)}</h2>
                <span class="status-pill"><span class="dot"></span>${online ? "Online" : "Offline"}</span>
              </div>
              <div class="subtitle">${this._escapeHtml(subtitle)}</div>
            </div>
          </div>
          ${map.emergencyBtn ? `<button class="stop-btn" id="emergencyBtn" type="button">■ All Off</button>` : ""}
        </div>

        ${
          hasSafetyAlert
            ? `<div class="alert" style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
                 <span>⚠ ${this._escapeHtml(lastTrip && lastTrip !== "None" ? lastTrip : "Leak / Burst Flow Alarm Triggered")}</span>
                 ${map.clearAlarmsBtn ? `<button type="button" id="clearAlarmsBtn" class="ctl-btn" style="padding:3px 8px;font-size:11px;">Clear</button>` : ""}
               </div>`
            : ""
        }

        <div class="chips">
          ${map.etoSensor ? `<button type="button" class="chip" data-more="${map.etoSensor.id}"><span class="chip-label">ETo</span><span class="chip-val">${this._escapeHtml(etoVal)}%</span></button>` : ""}
          ${map.waterScaleNum && Number(waterScaleVal) !== 100 ? `<button type="button" class="chip" data-more="${map.waterScaleNum.id}"><span class="chip-label">Scale</span><span class="chip-val">${this._escapeHtml(waterScaleVal)}%</span></button>` : ""}
          ${map.flowSensor ? `<button type="button" class="chip" data-more="${map.flowSensor.id}"><span class="chip-label">Flow</span><span class="chip-val">${flowDisabled ? "Disabled" : `${this._escapeHtml(flowState)} L/m`}</span></button>` : ""}
          ${map.rainBinary ? `<button type="button" class="chip" data-more="${map.rainBinary.id}"><span class="chip-label">Rain</span><span class="chip-val">${rainDisabled ? "Disabled" : rainWet ? "Wet" : "Dry"}</span></button>` : ""}
          ${map.firmwareUpdate ? `<button type="button" class="chip ${fwUpdateAvail ? "update-avail" : ""}" data-more="${map.firmwareUpdate.id}"><span class="chip-label">FW</span><span class="chip-val">${fwUpdateAvail ? "Update Ready" : `v${this._escapeHtml(fwInstalled || "?")}`}</span></button>` : ""}
        </div>

        <div class="grid">
          ${map.valves
            .map((v) => {
              const isOpen = v.stateObj.state === "open";
              const label = this._cleanZoneName(v, deviceName);
              const sub = isOpen
                ? remainingSecs > 0 && openValves.length === 1
                  ? `Open · ${this._fmtSecs(remainingSecs)}`
                  : "Open"
                : v.stateObj.state === "unavailable"
                  ? "Unavailable"
                  : "Closed";
              return `
                <button type="button" class="zone ${isOpen ? "open" : ""}" data-valve="${v.id}">
                  <div class="zone-row">
                    <div class="zone-icon"><ha-icon icon="mdi:water"></ha-icon></div>
                    <div class="zone-meta">
                      <div class="zone-name">${this._escapeHtml(label)}</div>
                      <div class="zone-state">${this._escapeHtml(sub)}</div>
                    </div>
                  </div>
                  ${isOpen ? `<div class="bar"><div class="bar-fill"></div></div>` : ""}
                </button>
              `;
            })
            .join("")}
        </div>

        <div class="footer">
          ${
            map.quickRunNum
              ? `<label class="slider-wrap">
                   <span>Quick-run</span>
                   <input id="quickSlider" type="range" min="${quickMin}" max="${Math.min(quickMax, 60)}" value="${quickMins}" />
                   <span class="slider-val" id="quickVal">${quickMins} min</span>
                 </label>`
              : `<span></span>`
          }
          <div class="actions">
            ${map.pauseSwitch ? `<button type="button" class="ctl-btn ${isPaused ? "active-warn" : ""}" id="pauseBtn">${isPaused ? "Resume" : "Pause"}</button>` : ""}
            ${map.rainDelaySwitch ? `<button type="button" class="ctl-btn ${isRainDelay ? "active-pri" : ""}" id="rainDelayBtn">Rain Delay 24h</button>` : ""}
            ${map.skipBtn ? `<button type="button" class="ctl-btn" id="skipBtn">Skip</button>` : ""}
          </div>
        </div>
      </ha-card>
    `;

    // Wire interactive event handlers
    this.shadowRoot.querySelectorAll("button[data-valve]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const eid = btn.getAttribute("data-valve");
        const isOpen = this._hass.states[eid]?.state === "open";
        this._call("valve", isOpen ? "close_valve" : "open_valve", { entity_id: eid });
      });
    });

    this.shadowRoot.querySelectorAll("button[data-more]").forEach((btn) => {
      btn.addEventListener("click", () => this._openMoreInfo(btn.getAttribute("data-more")));
    });

    const emergencyBtn = this.shadowRoot.getElementById("emergencyBtn");
    if (emergencyBtn && map.emergencyBtn) {
      emergencyBtn.addEventListener("click", () =>
        this._call("button", "press", { entity_id: map.emergencyBtn.id })
      );
    }

    const pauseBtn = this.shadowRoot.getElementById("pauseBtn");
    if (pauseBtn && map.pauseSwitch) {
      pauseBtn.addEventListener("click", () =>
        this._call("switch", "toggle", { entity_id: map.pauseSwitch.id })
      );
    }

    const rainDelayBtn = this.shadowRoot.getElementById("rainDelayBtn");
    if (rainDelayBtn && map.rainDelaySwitch) {
      rainDelayBtn.addEventListener("click", () =>
        this._call("switch", "toggle", { entity_id: map.rainDelaySwitch.id })
      );
    }

    const skipBtn = this.shadowRoot.getElementById("skipBtn");
    if (skipBtn && map.skipBtn) {
      skipBtn.addEventListener("click", () =>
        this._call("button", "press", { entity_id: map.skipBtn.id })
      );
    }

    const clearAlarmsBtn = this.shadowRoot.getElementById("clearAlarmsBtn");
    if (clearAlarmsBtn && map.clearAlarmsBtn) {
      clearAlarmsBtn.addEventListener("click", () =>
        this._call("button", "press", { entity_id: map.clearAlarmsBtn.id })
      );
    }

    const quickSlider = this.shadowRoot.getElementById("quickSlider");
    const quickVal = this.shadowRoot.getElementById("quickVal");
    if (quickSlider && map.quickRunNum) {
      quickSlider.addEventListener("input", () => {
        if (quickVal) quickVal.textContent = `${quickSlider.value} min`;
      });
      quickSlider.addEventListener("change", () => {
        this._call("number", "set_value", {
          entity_id: map.quickRunNum.id,
          value: Number(quickSlider.value),
        });
      });
    }
  }
}

if (!customElements.get("sprinklrs-card")) {
  customElements.define("sprinklrs-card", SprinklrsCard);
}

window.customCards = window.customCards || [];
if (!window.customCards.some((c) => c.type === "sprinklrs-card")) {
  window.customCards.push({
    type: "sprinklrs-card",
    name: "sprinklrs Irrigation Controller",
    description: "Zero-config card that automatically maps all sprinklrs MQTT valves, weather ETo, flow, rain delay, and controls from a single device.",
    preview: true,
    documentationURL: "https://github.com/Krazy998/sprinklrs/blob/main/docs/HOME_ASSISTANT.md",
  });
}

console.info(`%c SPRINKLRS-CARD %c v${CARD_VERSION} `, "color:#fff;background:#10b981;font-weight:bold;", "color:#10b981;background:#0f172a;");

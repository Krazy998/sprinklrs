#!/usr/bin/env bash
# ==============================================================================
#  sprinklrs — Interactive Raspberry Pi (OSPi) Installer
#  https://github.com/Krazy998/sprinklrs
#
#  Features:
#    - Proxmox Community Scripts style interactive menu (whiptail + ANSI fallback)
#    - Detects running/installed OpenSprinkler Firmware and safely stops/removes it
#    - Downloads signed ARM64/ARMv7 release binary from GitHub Releases
#    - Verifies SHA-256 checksum & Ed25519 release signature
#    - Configures hardened non-root `sprinkler` user, `gpio` group, and systemd watchdog
# ==============================================================================

set -euo pipefail

APP_NAME="sprinklrs"
REPO="Krazy998/sprinklrs"
RELEASE_PUBLIC_KEY_HEX="43ac4c4a6c21bd8ee3b2b06554600d252efde2343b4e262a2aa5a723b47e4750"

SERVICE_USER="sprinkler"
INSTALL_DIR="/opt/sprinklrs"
DATA_DIR="/var/lib/sprinklrs"
CONFIG_DIR="/etc/sprinklrs"
ENV_FILE="${CONFIG_DIR}/env"
SERVICE_FILE="/etc/systemd/system/sprinklrs.service"

# Defaults
BIND_PORT="8080"
NUM_BOARDS="1"
DRY_RUN="false"
GITHUB_TOKEN="${SPRINKLRS_GITHUB_TOKEN:-${GH_PAT:-}}"

# ANSI colors
RD='\033[0;31m'
GN='\033[0;32m'
YW='\033[1;33m'
CY='\033[0;36m'
WH='\033[1;37m'
CL='\033[0m'

CM="${GN}✔${CL}"
CROSS="${RD}✖${CL}"
INFO="${CY}➜${CL}"
WARN="${YW}⚠${CL}"

HAS_WHIPTAIL=false
if command -v whiptail >/dev/null 2>&1 && [[ -e /dev/tty ]]; then
  HAS_WHIPTAIL=true
fi

header_info() {
  clear 2>/dev/null || true
  cat <<'EOF'
   ____             _       _    _
  / ___| _ __  _ __(_)_ __ | | _| |_ __ ___
  \___ \| '_ \| '__| | '_ \| |/ / | '__/ __|
   ___) | |_) | |  | | | | |   <| | |  \__ \
  |____/| .__/|_|  |_|_| |_|_|\_\_|_|  |___/
        |_|  Raspberry Pi OSPi Irrigation Controller
EOF
  echo -e "  ${CY}https://github.com/${REPO}${CL}"
  echo -e "  ${WH}────────────────────────────────────────────────────${CL}\n"
}

msg_info() { echo -e " ${INFO} ${WH}$1${CL}"; }
msg_ok()   { echo -e " ${CM} ${GN}$1${CL}"; }
msg_warn() { echo -e " ${WARN} ${YW}$1${CL}"; }
msg_err()  { echo -e " ${CROSS} ${RD}$1${CL}" >&2; }

die() {
  msg_err "$1"
  exit 1
}

# ---- Interactive UI Wrappers (whiptail with clean terminal fallback) ----

ui_yesno() {
  local title="$1" prompt="$2" default_no="${3:-false}"
  if [[ "$HAS_WHIPTAIL" == true ]]; then
    local extra=()
    [[ "$default_no" == true ]] && extra+=(--defaultno)
    whiptail --backtitle "sprinklrs Installer" --title "$title" "${extra[@]}" \
      --yesno "$prompt" 14 68 </dev/tty
    return $?
  else
    local ans
    echo -e "\n${YW}[$title]${CL} $prompt"
    if [[ "$default_no" == true ]]; then
      read -r -p "Continue? [y/N]: " ans </dev/tty || ans="n"
      [[ "${ans,,}" == "y" || "${ans,,}" == "yes" ]]
    else
      read -r -p "Continue? [Y/n]: " ans </dev/tty || ans="y"
      [[ -z "$ans" || "${ans,,}" == "y" || "${ans,,}" == "yes" ]]
    fi
  fi
}

ui_menu() {
  local title="$1" prompt="$2"
  shift 2
  if [[ "$HAS_WHIPTAIL" == true ]]; then
    whiptail --backtitle "sprinklrs Installer" --title "$title" \
      --menu "$prompt" 16 70 6 "$@" 3>&1 1>&2 2>&3 </dev/tty
  else
    echo -e "\n${CY}=== $title ===${CL}" >&2
    echo -e "$prompt\n" >&2
    local items=("$@")
    local i=0
    while [[ $i -lt ${#items[@]} ]]; do
      echo -e "  ${WH}${items[$i]})${CL} ${items[$((i + 1))]}" >&2
      i=$((i + 2))
    done
    local choice
    read -r -p "Select option: " choice </dev/tty
    echo "$choice"
  fi
}

ui_input() {
  local title="$1" prompt="$2" default_val="$3"
  if [[ "$HAS_WHIPTAIL" == true ]]; then
    whiptail --backtitle "sprinklrs Installer" --title "$title" \
      --inputbox "$prompt" 11 68 "$default_val" 3>&1 1>&2 2>&3 </dev/tty
  else
    local val
    read -r -p "$prompt [$default_val]: " val </dev/tty || val=""
    echo "${val:-$default_val}"
  fi
}

ui_password() {
  local title="$1" prompt="$2"
  if [[ "$HAS_WHIPTAIL" == true ]]; then
    whiptail --backtitle "sprinklrs Installer" --title "$title" \
      --passwordbox "$prompt" 12 68 3>&1 1>&2 2>&3 </dev/tty
  else
    local val
    read -r -s -p "$prompt: " val </dev/tty || val=""
    echo "" >&2
    echo "$val"
  fi
}

# ---- Preflight Checks ----

require_root() {
  if [[ "${EUID}" -ne 0 ]]; then
    die "Please run this installer as root (e.g. with sudo)."
  fi
}

detect_target() {
  local arch
  arch="$(uname -m)"
  case "$arch" in
    aarch64|arm64)
      TARGET_TRIPLE="aarch64-unknown-linux-gnu"
      ;;
    armv7l|armv7hf|armhf)
      TARGET_TRIPLE="armv7-unknown-linux-gnueabihf"
      ;;
    *)
      msg_warn "Detected non-ARM architecture: ${arch} (Raspberry Pi 4 uses aarch64 or armv7l)."
      if ! ui_yesno "Unsupported Architecture" \
        "Prebuilt releases target Raspberry Pi (aarch64 / armv7l), but this host is '${arch}'.\n\nContinue anyway (not recommended unless testing)?"; then
        exit 0
      fi
      TARGET_TRIPLE="aarch64-unknown-linux-gnu"
      ;;
  esac
  msg_ok "Detected target architecture: ${TARGET_TRIPLE}"
}

check_dependencies() {
  local missing=()
  for cmd in curl sha256sum systemctl useradd usermod; do
    command -v "$cmd" >/dev/null 2>&1 || missing+=("$cmd")
  done
  if [[ ${#missing[@]} -gt 0 ]]; then
    msg_info "Installing missing system packages: ${missing[*]}"
    apt-get update -qq && apt-get install -y -qq curl coreutils systemd passwd >/dev/null
  fi
}

# ---- OpenSprinkler Detection & Removal Guard ----

check_opensprinkler_conflict() {
  local found_items=()
  local found_services=()
  local found_init=()
  local found_dirs=()
  local is_running=false

  for svc in OpenSprinkler.service opensprinkler.service ospi.service; do
    if systemctl list-unit-files "$svc" 2>/dev/null | grep -q "$svc" || [[ -f "/etc/systemd/system/${svc}" ]]; then
      found_services+=("$svc")
      found_items+=("systemd service: ${svc}")
      if systemctl is-active --quiet "$svc" 2>/dev/null; then
        is_running=true
      fi
    fi
  done

  for init_script in /etc/init.d/OpenSprinkler.sh /etc/init.d/opensprinkler; do
    if [[ -e "$init_script" ]]; then
      found_init+=("$init_script")
      found_items+=("init.d script: ${init_script}")
    fi
  done

  if pgrep -fi "OpenSprinkler" >/dev/null 2>&1; then
    is_running=true
    found_items+=("running process: OpenSprinkler")
  fi

  for dir in /home/*/OpenSprinkler-Firmware /opt/OpenSprinkler* /usr/local/OpenSprinkler*; do
    if [[ -d "$dir" ]]; then
      found_dirs+=("$dir")
      found_items+=("directory: ${dir}")
    fi
  done

  if [[ ${#found_items[@]} -eq 0 ]]; then
    msg_ok "No existing OpenSprinkler installation detected."
    return 0
  fi

  local summary=""
  for item in "${found_items[@]}"; do
    summary="${summary}  • ${item}\n"
  done

  msg_warn "Existing OpenSprinkler installation detected!"
  echo -e "$summary"

  local status_line="Installed (not currently running)"
  [[ "$is_running" == true ]] && status_line="CURRENTLY RUNNING"

  local action
  action=$(ui_menu "OpenSprinkler Conflict Detected!" \
    "OpenSprinkler Firmware was detected (${status_line}):\n\n${summary}\nRunning OpenSprinkler and sprinklrs on the same OSPi board will clash on GPIO pins 22/27/4/17 and port 8080.\n\nHow would you like to proceed?" \
    "remove"  "Stop, disable, backup config & remove OpenSprinkler services (Recommended)" \
    "disable" "Stop & disable OpenSprinkler auto-start (keep firmware files)" \
    "abort"   "Abort install — I will remove OpenSprinkler manually first") || action="abort"

  case "$action" in
    remove)
      msg_info "Stopping and removing OpenSprinkler services..."
      for svc in "${found_services[@]}"; do
        systemctl stop "$svc" 2>/dev/null || true
        systemctl disable "$svc" 2>/dev/null || true
        rm -f "/etc/systemd/system/${svc}"
      done
      for init_script in "${found_init[@]}"; do
        "$init_script" stop 2>/dev/null || true
        update-rc.d "$(basename "$init_script")" remove 2>/dev/null || true
        rm -f "$init_script"
      done
      pkill -fi "OpenSprinkler" 2>/dev/null || true
      systemctl daemon-reload

      # Backup OpenSprinkler nvm.dat if present before offering directory removal
      local backup_dir="/var/backups/opensprinkler-$(date +%Y%m%d-%H%M%S)"
      for dir in "${found_dirs[@]}"; do
        if [[ -f "${dir}/nvm.dat" ]]; then
          mkdir -p "$backup_dir"
          cp -a "${dir}/nvm.dat" "${backup_dir}/"
          msg_ok "Backed up OpenSprinkler config to ${backup_dir}/nvm.dat"
        fi
        if ui_yesno "Remove OpenSprinkler Directory?" \
          "Delete OpenSprinkler firmware directory:\n\n  ${dir}\n\n(Any nvm.dat backup was saved to ${backup_dir})"; then
          rm -rf "$dir"
          msg_ok "Removed ${dir}"
        fi
      done
      msg_ok "OpenSprinkler stopped and disabled — safe to install sprinklrs."
      ;;
    disable)
      msg_info "Stopping and disabling OpenSprinkler..."
      for svc in "${found_services[@]}"; do
        systemctl stop "$svc" 2>/dev/null || true
        systemctl disable "$svc" 2>/dev/null || true
      done
      for init_script in "${found_init[@]}"; do
        "$init_script" stop 2>/dev/null || true
        update-rc.d "$(basename "$init_script")" disable 2>/dev/null || true
      done
      pkill -fi "OpenSprinkler" 2>/dev/null || true
      msg_ok "OpenSprinkler stopped and disabled from auto-start."
      ;;
    *)
      msg_warn "Installation aborted. Please stop and remove OpenSprinkler first, then re-run this installer."
      exit 0
      ;;
  esac
}

# ---- Configuration Wizard ----

configure_options() {
  local mode
  mode=$(ui_menu "Installation Mode" \
    "Choose installation configuration for ${APP_NAME}:" \
    "default"  "Default Settings (non-root user, port 8080, 1 OSPi board, live GPIO)" \
    "advanced" "Advanced Settings (custom port, expansion boards, Dry-Run simulator)") || exit 0

  if [[ "$mode" == "advanced" ]]; then
    BIND_PORT=$(ui_input "HTTP Server Port" \
      "Enter the TCP port for the sprinklrs web UI & API:" "$BIND_PORT") || exit 0
    if ! [[ "$BIND_PORT" =~ ^[0-9]+$ ]] || (( BIND_PORT < 1 || BIND_PORT > 65535 )); then
      die "Invalid TCP port: ${BIND_PORT}"
    fi

    NUM_BOARDS=$(ui_input "OSPi Station Boards (1-9)" \
      "Number of chained 8-station 74HC595 boards (1 = 8 zones, 2 = 16 zones, ..., 9 = 72 zones).\nYou can also change this live in the Web UI later:" "$NUM_BOARDS") || exit 0
    if ! [[ "$NUM_BOARDS" =~ ^[1-9]$ ]]; then
      die "Invalid board count (must be 1..9): ${NUM_BOARDS}"
    fi

    local hw_mode
    hw_mode=$(ui_menu "Hardware Mode" \
      "Select valve driver mode:" \
      "gpio"   "Live OSPi 74HC595 GPIO Hardware (Recommended for Raspberry Pi)" \
      "dryrun" "Dry-Run Simulator (No physical valves energized — safe for testing)") || exit 0
    [[ "$hw_mode" == "dryrun" ]] && DRY_RUN="true" || DRY_RUN="false"
  else
    # Check if /dev/gpiomem exists; if missing, offer dry-run cleanly
    if [[ ! -e /dev/gpiomem ]]; then
      msg_warn "/dev/gpiomem not found on this host."
      if ui_yesno "No Raspberry Pi GPIO Detected" \
        "/dev/gpiomem was not found.\n\nEnable Dry-Run Simulator mode so sprinklrs can start without OSPi hardware?"; then
        DRY_RUN="true"
      fi
    fi
  fi
}

# ---- GitHub Release Download & Verification ----

fetch_release_json() {
  local api_url="https://api.github.com/repos/${REPO}/releases/latest"
  local auth_args=()
  if [[ -n "$GITHUB_TOKEN" ]]; then
    auth_args=(-H "Authorization: Bearer ${GITHUB_TOKEN}")
  fi
  curl -sS -w "\n%{http_code}" \
    -H "Accept: application/vnd.github+json" \
    -H "User-Agent: sprinklrs-installer/1.0" \
    "${auth_args[@]}" \
    "$api_url"
}

download_and_verify_binary() {
  local resp http_code body
  resp="$(fetch_release_json)"
  http_code="$(echo "$resp" | tail -n1)"
  body="$(echo "$resp" | sed '$d')"

  # Handle GitHub API rate limiting (403) or private-fork access (401/404) gracefully
  if [[ "$http_code" == "403" && -z "$GITHUB_TOKEN" ]]; then
    msg_warn "GitHub API returned HTTP 403 (unauthenticated rate limit may be reached on this IP)."
    if ui_yesno "GitHub API Rate Limit" \
      "GitHub returned HTTP 403 (API rate limit). Would you like to provide a GitHub token to retry now?" true; then
      GITHUB_TOKEN=$(ui_password "Optional GitHub Token" \
        "Enter a GitHub Personal Access Token to retry downloading the latest release:") || die "Cancelled."
      resp="$(fetch_release_json)"
      http_code="$(echo "$resp" | tail -n1)"
      body="$(echo "$resp" | sed '$d')"
    fi
  elif [[ ( "$http_code" == "401" || "$http_code" == "404" ) && -z "$GITHUB_TOKEN" ]]; then
    msg_warn "GitHub Releases returned HTTP ${http_code} for ${REPO}."
    if ui_yesno "Release Not Accessible" \
      "GitHub returned HTTP ${http_code}. If you are installing from a private fork, provide a read-only GitHub PAT to retry?" true; then
      GITHUB_TOKEN=$(ui_password "GitHub Token (Private Fork)" \
        "Enter a read-only GitHub PAT for ${REPO}:") || die "Cancelled."
      resp="$(fetch_release_json)"
      http_code="$(echo "$resp" | tail -n1)"
      body="$(echo "$resp" | sed '$d')"
    fi
  fi

  if [[ "$http_code" != "200" ]]; then
    die "Failed to fetch latest release from GitHub (HTTP ${http_code}). Ensure internet access and a published release on ${REPO}."
  fi

  local bin_name="sprinklrs-${TARGET_TRIPLE}"
  local sha_name="${bin_name}.sha256"
  local sig_name="${bin_name}.sig"

  # Parse tag and asset API URLs using python3 (standard on Raspberry Pi OS) or grep/sed fallback
  if ! command -v python3 >/dev/null 2>&1; then
    die "python3 is required to parse GitHub Releases JSON."
  fi

  local parsed
  parsed="$(RELEASE_JSON="$body" python3 - "$bin_name" "$sha_name" "$sig_name" <<'PYEOF'
import json, os, sys
data = json.loads(os.environ["RELEASE_JSON"])
tag = data.get("tag_name", "")
assets = {a["name"]: a["url"] for a in data.get("assets", [])}
for name in sys.argv[1:]:
    if name not in assets:
        print(f"MISSING:{name}", file=sys.stderr)
        sys.exit(1)
print(tag)
for name in sys.argv[1:]:
    print(assets[name])
PYEOF
)" || die "Release is missing required artifacts for ${TARGET_TRIPLE} (.bin, .sha256, .sig)."

  local tag bin_url sha_url sig_url
  tag="$(echo "$parsed" | sed -n '1p')"
  bin_url="$(echo "$parsed" | sed -n '2p')"
  sha_url="$(echo "$parsed" | sed -n '3p')"
  sig_url="$(echo "$parsed" | sed -n '4p')"

  msg_info "Downloading ${APP_NAME} ${tag} (${TARGET_TRIPLE})..."
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT

  local auth_args=()
  [[ -n "$GITHUB_TOKEN" ]] && auth_args=(-H "Authorization: Bearer ${GITHUB_TOKEN}")

  curl -fsSL "${auth_args[@]}" -H "Accept: application/octet-stream" -o "${TMP_DIR}/${bin_name}" "$bin_url"
  curl -fsSL "${auth_args[@]}" -H "Accept: application/octet-stream" -o "${TMP_DIR}/${sha_name}" "$sha_url"
  curl -fsSL "${auth_args[@]}" -H "Accept: application/octet-stream" -o "${TMP_DIR}/${sig_name}" "$sig_url"
  msg_ok "Downloaded ${bin_name} (${tag})"

  # Verify SHA-256 checksum
  msg_info "Verifying SHA-256 checksum..."
  (cd "$TMP_DIR" && sha256sum -c "$sha_name" >/dev/null) || die "SHA-256 checksum verification FAILED!"
  msg_ok "SHA-256 checksum verified"

  # Verify Ed25519 signature if python3-cryptography is installed
  if python3 -c "import cryptography" 2>/dev/null; then
    msg_info "Verifying Ed25519 cryptographic signature..."
    python3 - "${TMP_DIR}/${bin_name}" "${TMP_DIR}/${sig_name}" "$RELEASE_PUBLIC_KEY_HEX" <<'PYEOF'
import pathlib, sys
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
payload = pathlib.Path(sys.argv[1]).read_bytes()
sig = bytes.fromhex(pathlib.Path(sys.argv[2]).read_text().strip())
pub = Ed25519PublicKey.from_public_bytes(bytes.fromhex(sys.argv[3]))
pub.verify(sig, payload)
PYEOF
    msg_ok "Ed25519 signature verified against baked-in public key"
  else
    msg_warn "python3-cryptography not installed; skipped Ed25519 signature check during bootstrap (sprinklrs self-updater verifies Ed25519 natively in Rust)."
  fi

  STAGED_BINARY="${TMP_DIR}/${bin_name}"
  INSTALLED_TAG="$tag"
}

# ---- Non-Root User, Directories & Hardened systemd Setup ----

setup_user_and_dirs() {
  msg_info "Configuring non-root user '${SERVICE_USER}' and GPIO permissions..."
  if ! getent group gpio >/dev/null 2>&1; then
    groupadd -r gpio
  fi
  if ! id -u "$SERVICE_USER" >/dev/null 2>&1; then
    useradd --system --no-create-home --shell /usr/sbin/nologin --groups gpio "$SERVICE_USER"
  else
    usermod -aG gpio "$SERVICE_USER"
  fi

  mkdir -p "$INSTALL_DIR" "$DATA_DIR" "$CONFIG_DIR"
  chown "${SERVICE_USER}:${SERVICE_USER}" "$INSTALL_DIR" "$DATA_DIR"
  chmod 0750 "$INSTALL_DIR" "$DATA_DIR"
  chown "root:${SERVICE_USER}" "$CONFIG_DIR"
  chmod 0750 "$CONFIG_DIR"
  msg_ok "Non-root user '${SERVICE_USER}' added to 'gpio' group"
}

install_binary_and_service() {
  msg_info "Installing ${APP_NAME} binary to ${INSTALL_DIR}/sprinklrs..."
  if systemctl is-active --quiet sprinklrs.service 2>/dev/null; then
    systemctl stop sprinklrs.service
  fi

  if [[ -f "${INSTALL_DIR}/sprinklrs" ]]; then
    local prev_ver
    prev_ver="$("${INSTALL_DIR}/sprinklrs" --version 2>/dev/null | awk '{print $2}' || true)"
    cp -a "${INSTALL_DIR}/sprinklrs" "${INSTALL_DIR}/sprinklrs.prev"
    chown "${SERVICE_USER}:${SERVICE_USER}" "${INSTALL_DIR}/sprinklrs.prev"
    if [[ -n "$prev_ver" ]]; then
      [[ "$prev_ver" == v* ]] || prev_ver="v${prev_ver}"
      printf '%s\n' "$prev_ver" > "${INSTALL_DIR}/sprinklrs.prev.version"
      chown "${SERVICE_USER}:${SERVICE_USER}" "${INSTALL_DIR}/sprinklrs.prev.version"
    fi
  fi
  install -m 0755 -o "$SERVICE_USER" -g "$SERVICE_USER" "$STAGED_BINARY" "${INSTALL_DIR}/sprinklrs"
  ln -sf "${INSTALL_DIR}/sprinklrs" /usr/local/bin/sprinklrs

  msg_info "Writing environment file ${ENV_FILE}..."
  umask 027
  {
    echo "# Managed by sprinklrs installer"
    echo "SPRINKLRS_BIND=0.0.0.0:${BIND_PORT}"
    echo "SPRINKLRS_DATA_DIR=${DATA_DIR}"
    echo "SPRINKLRS_DRY_RUN=${DRY_RUN}"
    if [[ "$NUM_BOARDS" != "1" ]]; then
      echo "# Initial expansion board override (remove to manage purely from Web UI)"
      echo "SPRINKLRS_BOARDS=${NUM_BOARDS}"
    fi
    if [[ -n "$GITHUB_TOKEN" ]]; then
      echo "SPRINKLRS_GITHUB_TOKEN=${GITHUB_TOKEN}"
    fi
  } > "$ENV_FILE"
  chown "root:${SERVICE_USER}" "$ENV_FILE"
  chmod 0640 "$ENV_FILE"

  msg_info "Installing hardened systemd service (${SERVICE_FILE})..."
  cat > "$SERVICE_FILE" <<EOF
[Unit]
Description=sprinklrs — Ultra-lightweight Rust OSPi Sprinkler Controller
After=network-online.target time-sync.target
Wants=network-online.target

[Service]
Type=notify
User=${SERVICE_USER}
Group=${SERVICE_USER}
SupplementaryGroups=gpio
WorkingDirectory=${DATA_DIR}
StateDirectory=sprinklrs
StateDirectoryMode=0750
EnvironmentFile=-${ENV_FILE}
ExecStart=${INSTALL_DIR}/sprinklrs --data-dir ${DATA_DIR}
Restart=on-failure
RestartSec=3
WatchdogSec=30
TimeoutStopSec=10
KillSignal=SIGTERM

# Security Hardening (non-root least-privilege)
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=${DATA_DIR} ${INSTALL_DIR}
DevicePolicy=closed
DeviceAllow=/dev/gpiomem rw
DeviceAllow=/dev/gpiochip0 rw
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
MemoryMax=128M
CPUQuota=50%

[Install]
WantedBy=multi-user.target
EOF

  systemctl daemon-reload
  systemctl enable --now sprinklrs.service
  msg_ok "systemd service enabled and started (non-root user: ${SERVICE_USER})"

  msg_info "Waiting for controller health check on port ${BIND_PORT}..."
  local ok=false
  for _ in $(seq 1 15); do
    if curl -fsS "http://127.0.0.1:${BIND_PORT}/api/health" >/dev/null 2>&1; then
      ok=true
      break
    fi
    sleep 1
  done

  if [[ "$ok" == true ]]; then
    msg_ok "sprinklrs ${INSTALLED_TAG} is healthy and responding!"
  else
    msg_warn "Service started, but health endpoint did not reply yet. Check: journalctl -u sprinklrs -n 30"
  fi
}

print_success_summary() {
  local ip
  ip="$(hostname -I 2>/dev/null | awk '{print $1}')"
  ip="${ip:-localhost}"

  echo ""
  echo -e "${GN}════════════════════════════════════════════════════════════${CL}"
  echo -e "  ${CM} ${WH}sprinklrs ${INSTALLED_TAG} installed successfully!${CL}"
  echo -e "${GN}════════════════════════════════════════════════════════════${CL}"
  echo -e "  ${WH}Web UI:${CL}       ${CY}http://${ip}:${BIND_PORT}${CL}"
  echo -e "  ${WH}Service User:${CL} ${SERVICE_USER} (non-root, gpio group)"
  echo -e "  ${WH}Hardware:${CL}     $( [[ "$DRY_RUN" == "true" ]] && echo "Dry-Run Simulator" || echo "OSPi 74HC595 GPIO" ) (${NUM_BOARDS} board(s) / $((NUM_BOARDS * 8)) stations)"
  echo -e "  ${WH}Config:${CL}       ${ENV_FILE}"
  echo -e "  ${WH}Database:${CL}     ${DATA_DIR}/sprinklrs.db (SQLite WAL)"
  echo -e "  ${WH}Logs:${CL}         journalctl -u sprinklrs -f"
  echo -e "${GN}════════════════════════════════════════════════════════════${CL}"
  echo -e "  Open the Web UI to create your Argon2id admin password!\n"
}

# ---- Uninstall & Status Actions ----

uninstall_sprinklrs() {
  if ! ui_yesno "Uninstall sprinklrs" \
    "Stop and remove the sprinklrs binary and systemd service?"; then
    exit 0
  fi

  systemctl stop sprinklrs.service 2>/dev/null || true
  systemctl disable sprinklrs.service 2>/dev/null || true
  rm -f "$SERVICE_FILE" /usr/local/bin/sprinklrs
  rm -rf "$INSTALL_DIR"
  systemctl daemon-reload
  msg_ok "Removed sprinklrs binary and systemd service."

  if ui_yesno "Remove Database & Config?" \
    "Also delete SQLite database (${DATA_DIR}) and config (${CONFIG_DIR})?" true; then
    rm -rf "$DATA_DIR" "$CONFIG_DIR"
    userdel "$SERVICE_USER" 2>/dev/null || true
    msg_ok "Removed database, config, and '${SERVICE_USER}' user."
  else
    msg_info "Preserved database in ${DATA_DIR} and config in ${CONFIG_DIR}."
  fi
}

show_status() {
  echo -e "\n${CY}=== sprinklrs Service Status ===${CL}"
  systemctl status sprinklrs.service --no-pager || true
  echo -e "\n${CY}=== Recent Logs ===${CL}"
  journalctl -u sprinklrs.service -n 20 --no-pager || true
}

# ---- Main Entrypoint ----

main() {
  header_info
  require_root

  local choice
  choice=$(ui_menu "sprinklrs Raspberry Pi Manager" \
    "Select an action:" \
    "install"   "Install or Update sprinklrs (Recommended)" \
    "status"    "View Service Status & Recent Logs" \
    "uninstall" "Uninstall sprinklrs") || exit 0

  case "$choice" in
    install)
      detect_target
      check_dependencies
      check_opensprinkler_conflict
      configure_options
      download_and_verify_binary
      setup_user_and_dirs
      install_binary_and_service
      print_success_summary
      ;;
    status)
      show_status
      ;;
    uninstall)
      uninstall_sprinklrs
      ;;
  esac
}

main "$@"

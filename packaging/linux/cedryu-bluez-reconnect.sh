#!/usr/bin/env bash
set -euo pipefail

# Auto-reconnect paired Bluetooth gamepads at boot for mouse-less operation.
if ! command -v bluetoothctl >/dev/null 2>&1; then
  exit 0
fi

mapfile -t paired_devices < <(bluetoothctl devices Paired | awk '{print $2}')
for mac in "${paired_devices[@]}"; do
  info="$(bluetoothctl info "$mac" 2>/dev/null || true)"
  if echo "$info" | grep -qiE "Gamepad|Joystick|Pro Controller|Wireless Controller|DualSense|Xbox"; then
    if ! echo "$info" | grep -q "Connected: yes"; then
      bluetoothctl connect "$mac" >/dev/null 2>&1 || true
    fi
  fi
done

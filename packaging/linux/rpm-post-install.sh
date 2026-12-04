#!/bin/sh
# Reload udev so the bundled Castlight rule takes effect without a reboot.

udevadm control --reload-rules && udevadm trigger || true

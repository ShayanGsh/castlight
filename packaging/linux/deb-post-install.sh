#!/bin/sh
# Reload udev so the bundled Castlight rule takes effect without a reboot.

if [ "$1" = "configure" ]; then
    udevadm control --reload-rules && udevadm trigger || true
fi

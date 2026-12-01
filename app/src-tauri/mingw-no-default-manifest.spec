# GCC spec fragment for x86_64-pc-windows-gnu.
#
# MinGW-w64's GCC appends its own `default-manifest.o` to every PE link via the
# `*endfile` spec. That object embeds a manifest without the
# Microsoft.Windows.Common-Controls 6.0 dependency, so linking it together with
# Tauri's application manifest makes GNU ld abort with
#   ".rsrc merge failure: multiple non-default manifests"
# (and keeping only MinGW's manifest makes the app crash at startup with
# STATUS_ENTRYPOINT_NOT_FOUND / 0xC0000139).
#
# This reproduces MinGW-w64's `*endfile` spec verbatim minus the
# `%:if-exists(default-manifest.o%s)` part, so Tauri's manifest is the only one
# embedded. build.rs passes it to the GNU linker driver with `-specs=`.
*endfile:
%{mdaz-ftz:crtfastmath.o%s;Ofast|ffast-math|funsafe-math-optimizations:%{!shared:%{!mno-daz-ftz:crtfastmath.o%s}}} %{fvtable-verify=none:%s;     fvtable-verify=preinit:vtv_end.o%s;     fvtable-verify=std:vtv_end.o%s} crtend.o%s

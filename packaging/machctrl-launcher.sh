#!/bin/bash
export WEBKIT_SKIA_ENABLE_CPU_RENDERING=1
exec /opt/machctrl/machctrl "$@"

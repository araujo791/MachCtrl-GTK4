#!/usr/bin/env bash
# Nome mantido por compatibilidade. Abre com o usuário atual.
set -e
cd "$(dirname "$0")"

BIN="src-tauri/target/release/machctrl"

# Compila se o binário ainda não foi gerado
if [ ! -f "$BIN" ]; then
  echo "Binário não encontrado — compilando (isso pode levar alguns minutos na primeira vez)…"
  npm install
  npm run tauri build
  # o tauri build gera o binário em target/release/
fi

export WEBKIT_SKIA_ENABLE_CPU_RENDERING=1
exec "$PWD/$BIN" "$@"

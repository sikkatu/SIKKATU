#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Шаг 0: платформа. Только читает и печатает OK, FAIL или INFO по каждому пункту.
# Формат строки: <имя пункта>\t<OK|FAIL|INFO>\t<подробность>
# Запуск: bash step0.sh  (переменная SIKKATU_API_URL — адрес API модели владельца)
# Код выхода всегда 0: скрипт сообщает, а не решает. Каждая строка FAIL получает в
# RESULT.md запись «что делаем вместо» (приёмка PR 0.1).
set -u

API_URL="${SIKKATU_API_URL:-https://api.example.com/v1/models}"

fails=0
log() {
  printf '%s\t%s\t%s\n' "$1" "$2" "$3"
  if [ "$2" = "FAIL" ]; then fails=$((fails + 1)); fi
}

# 1. Архитектура (ждём aarch64)
arch=$(uname -m)
if [ "$arch" = "aarch64" ] || [ "$arch" = "arm64" ]; then
  log "arch" "OK" "uname -m = $arch (ждём aarch64)"
else
  log "arch" "FAIL" "uname -m = $arch (ждём aarch64)"
fi

# 2. Библиотека C
libc_line=$(getconf GNU_LIBC_VERSION 2>/dev/null)
if [ -n "$libc_line" ]; then
  log "libc" "OK" "getconf GNU_LIBC_VERSION = $libc_line"
else
  libc_line=$(ldd --version 2>/dev/null | head -1)
  if echo "$libc_line" | grep -qi musl; then
    log "libc" "INFO" "musl: $libc_line"
  elif [ -n "$libc_line" ]; then
    log "libc" "OK" "ldd --version = $libc_line"
  else
    log "libc" "FAIL" "не удалось определить libc"
  fi
fi

# 3. Rust: rustc и cargo, нужен rustc не ниже 1.99
if command -v rustc >/dev/null 2>&1; then
  rt=$(rustc -vV | sed -n 's/^rustc \([0-9.]*\).*/\1/p')
  rt_maj=$(echo "$rt" | cut -d. -f1)
  rt_min=$(echo "$rt" | cut -d. -f2)
  if [ "$rt_maj" -gt 1 ] || { [ "$rt_maj" -eq 1 ] && [ "$rt_min" -ge 99 ]; }; then
    log "rustc" "OK" "rustc $rt (нужно не ниже 1.99)"
  else
    log "rustc" "FAIL" "rustc $rt (нужно не ниже 1.99)"
  fi
else
  log "rustc" "FAIL" "rustc не найден"
fi
if command -v cargo >/dev/null 2>&1; then
  log "cargo" "OK" "$(cargo -V)"
else
  log "cargo" "FAIL" "cargo не найден"
fi
if command -v rustup >/dev/null 2>&1; then
  log "rustup" "INFO" "$(rustup toolchain list | tr '\n' '; ')"
else
  log "rustup" "INFO" "нет; новее 1.99 этим способом не поставить"
fi

# 4. Инструменты сборки
for t in cc make cmake git python3; do
  if command -v "$t" >/dev/null 2>&1; then
    log "$t" "OK" "$(command -v "$t")"
  else
    log "$t" "FAIL" "$t не найден"
  fi
done

# 5. libhdf5 (нужен suanPan)
if command -v pkg-config >/dev/null 2>&1; then
  h5=$(pkg-config --modversion hdf5 2>/dev/null)
  if [ -n "$h5" ]; then
    log "libhdf5" "OK" "pkg-config --modversion hdf5 = $h5"
  else
    log "libhdf5" "FAIL" "hdf5 не найден через pkg-config"
  fi
elif ldconfig -p 2>/dev/null | grep -q 'libhdf5'; then
  log "libhdf5" "OK" "libhdf5 найдена через ldconfig (pkg-config нет)"
else
  log "libhdf5" "FAIL" "нет pkg-config и libhdf5 в ldconfig: hdf5 не проверить"
fi

# 6. Диск и память
log "df-home" "INFO" "$(df -h "$HOME" | tail -1 | tr -s ' ')"
log "df-sdcard" "INFO" "$(df -h /sdcard 2>/dev/null | tail -1 | tr -s ' ')"
if command -v free >/dev/null 2>&1; then
  log "free-m" "INFO" "$(free -m | awk '/^Mem:/{printf "total=%sMB used=%sMB free=%sMB", $2, $3, $4}')"
else
  log "free-m" "INFO" "$(awk '/^MemTotal:/{t=$2}/^MemAvailable:/{a=$2}END{printf "total=%dMB available=%dMB", t/1024, a/1024}' /proc/meminfo)"
fi
log "nproc" "INFO" "nproc = $(nproc)"

# 7. Сборка пробного крейта с serde_json, httparse и ureq (время сборки)
probe="$PWD/.step0-probe"
rm -rf "$probe"
mkdir -p "$probe/src"
cat > "$probe/Cargo.toml" <<'EOF'
[package]
name = "step0-probe"
version = "0.1.0"
edition = "2021"

[dependencies]
serde_json = "1"
httparse = "1"
ureq = { version = "2", features = ["tls"] }
EOF
cat > "$probe/src/main.rs" <<'EOF'
fn main() {
    let _ = serde_json::json!({"ok": true});
    let mut headers = [httparse::EMPTY_HEADER; 4];
    let mut req = httparse::Request::new(&mut headers);
    let _ = req.parse(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    println!("probe ok");
}
EOF
t0=$(date +%s)
if (cd "$probe" && cargo build --release >/dev/null 2>&1); then
  t1=$(date +%s)
  log "probe-build" "OK" "сборка serde_json+httparse+ureq за $((t1-t0)) с (bin: $(stat -c %s "$probe/target/release/step0-probe" 2>/dev/null) байт)"
else
  log "probe-build" "FAIL" "пробный крейт не собрался"
fi

# 8. HTTPS-запрос к API модели владельца (TLS + сеть): 401 без ключа достаточно
cat > "$probe/src/main.rs" <<'EOF'
fn main() {
    let url = std::env::var("SIKKATU_API_URL").expect("SIKKATU_API_URL");
    match ureq::get(&url).call() {
        Ok(r) => println!("HTTP {}", r.status()),
        Err(ureq::Error::Status(code, _)) => println!("HTTP {} (без ключа -- норм)", code),
        Err(e) => println!("ERR {}", e),
    }
}
EOF
out=$(cd "$probe" && SIKKATU_API_URL="$API_URL" timeout 30 cargo run --release --quiet 2>/dev/null)
if echo "$out" | grep -q '^HTTP'; then
  log "tls-net" "OK" "$out"
else
  log "tls-net" "FAIL" "нет ответа от $API_URL: $out"
fi

rm -rf "$probe"
log "summary" "INFO" "строк FAIL: $fails (у каждой нужна запись «что делаем вместо» в RESULT.md)"
exit 0

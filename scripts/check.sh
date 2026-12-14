#!/usr/bin/env bash
# Полная проверка проекта (ADR-0004 п. 1; план этапа 0, S0-07). Linux.
# Запуск из корня репозитория: scripts/check.sh
# Выполняет все проверки, в конце печатает упавшие; код выхода ненулевой, если упала хоть одна.
set -u
cd "$(dirname "$0")/.."
failed=()

step() {
  local name="$1"; shift
  echo "=== $name"
  if ! "$@"; then failed+=("$name"); echo "!!! УПАЛО: $name"; fi
}

step "rustfmt"               cargo fmt --all --check
step "clippy"                cargo clippy --workspace --all-targets --locked -- -D warnings
step "clippy (feature ts)"   cargo clippy -p redakcia-app --all-targets --features ts --locked -- -D warnings
step "clippy (feature proto)" cargo clippy -p redakcia-app --all-targets --features proto --locked -- -D warnings
step "cargo test"            cargo test --workspace --locked
step "cargo test (feature proto)" cargo test -p redakcia-app --features proto --locked
step "архитектура"           cargo run -q --locked -p rdk-tool-check-arch --bin check-arch
step "cargo deny"            cargo deny --locked check
step "cargo audit"           cargo audit
step "pnpm install"          pnpm -C ui install --frozen-lockfile
step "pnpm lint"             pnpm -C ui lint
step "pnpm typecheck"        pnpm -C ui typecheck
step "pnpm test"             pnpm -C ui test
step "pnpm audit"            pnpm -C ui audit --prod
# E2E (S0-11): сам прогон требует окна и драйверов; здесь только зависимости и типы.
step "e2e: pnpm install"     pnpm -C tests/e2e install --frozen-lockfile
step "e2e: typecheck"        pnpm -C tests/e2e typecheck

echo
if [ ${#failed[@]} -eq 0 ]; then
  echo "ВСЕ ПРОВЕРКИ ПРОЙДЕНЫ"
else
  echo "УПАЛИ ПРОВЕРКИ (${#failed[@]}):"
  printf '  - %s\n' "${failed[@]}"
  exit 1
fi

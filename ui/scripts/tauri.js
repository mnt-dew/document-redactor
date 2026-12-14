// Обёртка CLI Tauri (S0-22): `pnpm tauri dev` собирает ядро с feature `proto` (прототипы
// этапа 0 — команда proto_layout_open и синтетический корпус), остальные команды
// (`pnpm tauri build` и др.) передаются без изменений, то есть без прототипов.
// Если в `dev` уже указаны --features/-f, они не меняются.
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { run } = require("@tauri-apps/cli");

const args = process.argv.slice(2);
const hasFeatures = args.some(
  (a) => a === "-f" || a === "--features" || a.startsWith("--features="),
);
if (args[0] === "dev" && !hasFeatures) {
  args.push("--features", "proto");
}

run(args, "pnpm tauri").catch((e) => {
  console.error(e);
  process.exit(1);
});

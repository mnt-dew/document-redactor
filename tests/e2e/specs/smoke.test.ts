// E2E-смоук (S0-11; ТЗ 4.2 «Тесты»: WebDriver `tauri-driver`, ТЗ 11, этап 0, критерий 1).
// Сценарий: окно приложения открылось, заголовок «Редакция», в строке состояния — версия.
//
// Запуск — scripts/e2e.ps1 (Windows); описание — tests/e2e/README.md.
// Переменные окружения:
//   E2E_APP            — путь к собранному приложению (по умолчанию target/debug/redakcia[.exe]);
//   E2E_NATIVE_DRIVER  — путь к msedgedriver (Windows) или WebKitWebDriver (Linux);
//   E2E_TAURI_DRIVER   — путь к tauri-driver (по умолчанию ищется в PATH);
//   E2E_PORT           — порт tauri-driver (по умолчанию — любой свободный).
import { after, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { remote } from "webdriverio";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const exe = process.platform === "win32" ? ".exe" : "";
const appPath = process.env["E2E_APP"] ?? path.join(repoRoot, "target", "debug", `redakcia${exe}`);

/** Версия приложения из `[workspace.package]` корневого Cargo.toml — её показывает ядро. */
function workspaceVersion(): string {
  const toml = readFileSync(path.join(repoRoot, "Cargo.toml"), "utf8");
  const section = toml.split(/^\[workspace\.package\]\s*$/m)[1]?.split(/^\[/m)[0] ?? "";
  const m = /^version\s*=\s*"([^"]+)"/m.exec(section);
  if (!m?.[1]) throw new Error("в Cargo.toml нет [workspace.package].version");
  return m[1];
}

/** Свободный порт: занять порт 0 и сразу освободить. */
async function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = createServer();
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address();
      srv.close(() => {
        if (addr && typeof addr === "object") resolve(addr.port);
        else reject(new Error("не удалось получить свободный порт"));
      });
    });
  });
}

/** Порт из E2E_PORT, если он свободен; иначе понятная ошибка. */
async function requestedPort(value: string): Promise<number> {
  const p = Number(value);
  if (!Number.isInteger(p) || p <= 0 || p > 65535) throw new Error(`E2E_PORT=${value}: не порт`);
  await new Promise<void>((resolve, reject) => {
    const srv = createServer();
    srv.once("error", (e: NodeJS.ErrnoException) => {
      reject(
        new Error(
          `E2E_PORT=${value} занят (${e.code ?? e.message}): закройте процесс на этом порту или не задавайте E2E_PORT`,
        ),
      );
    });
    srv.listen(p, "127.0.0.1", () => srv.close(() => resolve()));
  });
  return p;
}

/** Завершает tauri-driver вместе с дочерними процессами (msedgedriver, приложение). */
function killTree(child: ChildProcess): void {
  if (child.exitCode !== null || child.signalCode !== null || child.pid === undefined) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)], { stdio: "ignore" });
  } else {
    child.kill();
  }
}

/** Ждёт, пока tauri-driver начнёт принимать соединения. */
async function waitForPort(p: number, timeoutMs: number): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const ok = await new Promise<boolean>((resolve) => {
      const s = connect({ host: "127.0.0.1", port: p }, () => {
        s.end();
        resolve(true);
      });
      s.on("error", () => {
        resolve(false);
      });
    });
    if (ok) return;
    if (Date.now() > deadline) throw new Error(`tauri-driver не открыл порт ${String(p)}`);
    await new Promise((r) => setTimeout(r, 200));
  }
}

describe("смоук: главное окно", () => {
  let driver: ChildProcess | undefined;
  let browser: WebdriverIO.Browser | undefined;

  before(async () => {
    assert.ok(
      existsSync(appPath),
      `нет приложения ${appPath}: соберите его (scripts/e2e.ps1 или pnpm tauri build --debug --no-bundle)`,
    );
    const envPort = process.env["E2E_PORT"];
    const port = envPort ? await requestedPort(envPort) : await freePort();
    const args = ["--port", String(port)];
    const native = process.env["E2E_NATIVE_DRIVER"];
    if (native) args.push("--native-driver", native);
    driver = spawn(process.env["E2E_TAURI_DRIVER"] ?? "tauri-driver", args, {
      stdio: ["ignore", "inherit", "inherit"],
    });
    const spawnError = new Promise<never>((_, reject) => {
      driver?.once("error", reject);
      driver?.once("exit", (code, signal) => {
        reject(
          new Error(
            `tauri-driver завершился до начала теста (код ${String(code)}, сигнал ${String(signal)})`,
          ),
        );
      });
    });
    // Отказ после успешного старта никто не ждёт — не превращать его в unhandledRejection.
    spawnError.catch(() => undefined);
    await Promise.race([waitForPort(port, 15_000), spawnError]);

    browser = await remote({
      hostname: "127.0.0.1",
      port,
      logLevel: "warn",
      // Создание сессии (запуск приложения) — до 60 с, без повторов: повтор запустил бы
      // второй экземпляр приложения.
      connectionRetryTimeout: 60_000,
      connectionRetryCount: 0,
      capabilities: {
        // tauri-driver сам подставляет нужные возможности для WebView2 / WebKitGTK.
        browserName: "wry",
        "tauri:options": { application: appPath },
      } as WebdriverIO.Capabilities,
    });
  });

  after(async () => {
    try {
      await browser?.deleteSession();
    } finally {
      if (driver) killTree(driver);
    }
  });

  it("окно открылось, заголовок «Редакция»", async () => {
    assert.ok(browser);
    const handles = await browser.getWindowHandles();
    assert.equal(handles.length, 1, "должно быть ровно одно окно");
    await browser.waitUntil(async () => (await browser?.getTitle()) === "Редакция", {
      timeout: 15_000,
      timeoutMsg: "заголовок окна не стал «Редакция»",
    });
  });

  it("в строке состояния показана версия", async () => {
    assert.ok(browser);
    const status = browser.$('footer[role="status"]');
    await status.waitForDisplayed({ timeout: 15_000 });
    const version = status.$('[data-testid="app-version"]');
    // Версия приходит из ядра командой app_info; «Ядро недоступно» — провал.
    try {
      await version.waitForDisplayed({ timeout: 15_000 });
    } catch (e) {
      // Текст строки состояния читаем только при неудаче — для понятного сообщения.
      const text = await status.getText().catch(() => "<не прочитан>");
      throw new Error(`версии нет в строке состояния: «${text}»`, { cause: e });
    }
    assert.equal(await version.getText(), `Редакция ${workspaceVersion()}`);
  });
});

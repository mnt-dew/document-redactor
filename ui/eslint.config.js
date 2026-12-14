// ESLint (ТЗ 4.2; план этапа 0, S0-04; ADR-0003 п. 4).
import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import prettier from "eslint-config-prettier";
import globals from "globals";

const TAURI_ONLY_IN_API = "разрешено только в src/core/api.ts (ADR-0003, SHELL-1).";

export default tseslint.config(
  { ignores: ["dist", "node_modules", "coverage", "src/core/generated"] },
  {
    files: ["**/*.{ts,tsx}"],
    extends: [
      js.configs.recommended,
      ...tseslint.configs.strictTypeChecked,
      ...tseslint.configs.stylisticTypeChecked,
    ],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: { "react-hooks": reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      // Доступ к системе — только через команды ядра (SHELL-1, ADR-0003 п. 4):
      // модуль @tauri-apps/* импортирует только src/core/api.ts.
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              group: ["@tauri-apps/*"],
              message: `Импорт @tauri-apps/* ${TAURI_ONLY_IN_API}`,
            },
          ],
        },
      ],
      // Обходные пути: динамический import(), require() и прямое обращение
      // к внутренностям Tauri (window.__TAURI_INTERNALS__, window.__TAURI__).
      "no-restricted-syntax": [
        "error",
        {
          selector: "ImportExpression[source.value=/^@tauri-apps\\u002F/]",
          message: `Динамический import @tauri-apps/* ${TAURI_ONLY_IN_API}`,
        },
        {
          selector: "ImportExpression[source.type!='Literal']",
          message: "Динамический import только со строковым литералом (проверка SHELL-1).",
        },
        {
          selector:
            "CallExpression[callee.name='require'][arguments.0.value=/^@tauri-apps\\u002F/]",
          message: `require("@tauri-apps/*") ${TAURI_ONLY_IN_API}`,
        },
        {
          selector: "Identifier[name=/^__TAURI(_INTERNALS|_IPC|_METADATA)?__$/]",
          message: `Обращение к внутренностям Tauri ${TAURI_ONLY_IN_API}`,
        },
        {
          selector: "Literal[value=/^__TAURI(_INTERNALS|_IPC|_METADATA)?__$/]",
          message: `Обращение к внутренностям Tauri ${TAURI_ONLY_IN_API}`,
        },
      ],
    },
  },
  {
    files: ["src/core/api.ts"],
    rules: { "no-restricted-imports": "off", "no-restricted-syntax": "off" },
  },
  {
    files: ["*.config.{js,ts}", "scripts/**/*.js"],
    languageOptions: { globals: globals.node },
  },
  {
    files: ["**/*.js"],
    extends: [tseslint.configs.disableTypeChecked],
  },
  prettier,
);

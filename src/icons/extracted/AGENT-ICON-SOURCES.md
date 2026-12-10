# Client icon sources

The following icons identify the corresponding clients. Their colors and shapes come from the listed client assets; they do not indicate affiliation or endorsement. Native client extracts use 128 by 128 pixels; official web assets retain their original resolution.

| File             | Recorded source                                                                                                                               |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `workbuddy.png`  | WorkBuddy 5.8.2, `Contents/Resources/icon.icns`                                                                                               |
| `qoder.png`      | Qoder CN 0.4.8, `Contents/Resources/icon.icns`                                                                                                |
| `doubaowork.png` | Doubao Work 2.32.14, `Contents/Resources/app.icns`                                                                                            |
| `trae.png`       | TRAE CN 3.4.4, `Contents/Resources/Trae CN.icns`                                                                                              |
| `trae-intl.png` | TRAE International 3.6.13, `Contents/Resources/Trae.icns`; native 128 by 128 pixel black-and-white application icon, extracted 2026-11-11 |
| `kimi-code.png`  | Kimi Code 1.1.0, `Contents/Resources/icon.icns`                                                                                               |
| `zcode.png`      | ZCode 3.15.3, `Contents/Resources/icon.icns`                                                                                                  |
| `qwen-code.png`  | [Qwen Code extension icon](https://github.com/QwenLM/qwen-code/blob/main/packages/vscode-ide-companion/assets/icon.png), retrieved 2026-10-19 |

Client icon names are mapped through `APP_ICON_NAME` in `src/config/appConfig.tsx`. Existing model-provider icons remain separate. Source identification does not replace review of the applicable distribution permissions or trademark terms.

`t3code.svg` is T3 Code's unmodified official production logo; its pinned source
and MIT notice are recorded in `third_party/t3code/NOTICE.md`.

`bosagent.png` is the 64 × 64 `icon_32x32@2x.png` extracted with `iconutil` from `Contents/Resources/icon.icns` in BosAgent 0.3.6 for macOS. The international (`dev.bosagent.app.global`) and domestic (`dev.bosagent.app.cn`) bundles contain identical PNGs at that size.

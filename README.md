# Mypassword.

**Your passwords. Your archives. Yours alone.**

你的密码，你的档案，你自己保管。

![Version](https://img.shields.io/badge/version-0.1.0-black)
![Platform](https://img.shields.io/badge/platform-Windows%20x64-lightgrey)
![License](https://img.shields.io/badge/license-MIT-blue)
![Storage](https://img.shields.io/badge/storage-local--first-green)

---

## About / 项目简介

Mypassword. 是一款以本地存储、个人控制和便携使用为核心的密码及个人数字档案管理工具。

不同于主要面向网页自动填充的传统密码管理器，Mypassword. 更侧重于个人数字信息的整理、归档与长期保存。

它可以用于管理网站账号、密码、软件许可证、恢复代码、重要链接，以及其他个人数字资产。

Mypassword. 使用 Markdown 作为数据存储格式，并通过 VeraCrypt 提供底层加密保护。

无需注册，无需云端账号，日常使用无需联网。

你的数据由你自己保存，也由你自己控制。

## Features / 功能特性

- 本地优先，不依赖云端服务器。
- 基于 Markdown 的开放数据格式。
- 卡片式密码及数字档案管理。
- 自定义字段、分类、搜索及拖动排序。
- 敏感字段隐藏与复制。
- 本地品牌图标匹配。
- CSV 导入和导出。
- 支持 Google 密码管理器 CSV 导入。
- VeraCrypt Manual 与 Managed 两种使用模式。
- Managed 模式下的自动挂载与卸载。
- 文件夹级 Portable 配置与相对路径支持。
- 原子文件写入、外部修改检测及删除备份。
- 挂载身份核验与文件访问边界保护。

## Download / 下载

请前往本仓库的 [Releases](../../releases) 页面下载 Windows x64 Portable 发行包。

当前版本：**v0.1.0 — Public Preview**

首次使用请阅读：

**[中文用户操作手册](USER_GUIDE.zh-CN.md)**

Mypassword. 本身无需安装。

VeraCrypt 不包含在发行 ZIP 内，请从其官方网站单独获取。

- VeraCrypt：https://veracrypt.io/en/Downloads.html
- Microsoft Edge WebView2：https://developer.microsoft.com/microsoft-edge/webview2/

### 系统要求

- Windows 11 x64
- Microsoft Edge WebView2 Runtime
- VeraCrypt
- 使用 VeraCrypt Portable 时所需的管理员权限

## Portable / 便携设计

Mypassword. 的程序配置保存在实际运行的 EXE 所在目录中。

推荐将程序、VeraCrypt Portable 和个人加密容器放在同一个文件夹内。

完成首次配置后的目录结构示例：

```text
Mypassword.Portable/
├── mypassword.exe
├── Vault.hc
├── VeraCrypt/
├── config/
│   └── config.json
├── USER_GUIDE.zh-CN.md
├── README.md
├── LICENSE
└── THIRD_PARTY_NOTICES.txt
```

其中：

- `Vault.hc` 是由用户独立创建的加密容器。
- `VeraCrypt/` 是用户自行下载并解压的官方便携版。
- `config/` 由程序运行时创建。

位于程序文件夹内部的 VeraCrypt 程序路径和容器路径会自动保存为相对路径；外部文件继续使用绝对路径。

在关闭程序并确认加密卷已经卸载后，可以将整个文件夹复制到其他磁盘、U 盘或另一台兼容的 Windows 电脑上。

若目标电脑的挂载盘符已被占用，需要重新选择空闲盘符。

便携设计不意味着完全没有外部运行依赖或系统运行痕迹。

## Usage / 使用方式

### Managed Mode

推荐用于独立密码库的日常管理。

1. 首次配置 VeraCrypt 程序、加密容器、挂载盘符及卷内密码库目录。
2. 点击 `Open my password vault`。
3. 在 VeraCrypt 原生窗口输入主密码。
4. 使用密码库。
5. 点击 `Lock`。

正常情况下，Mypassword. 会协助挂载加密卷，并在使用结束后卸载由本次应用会话负责挂载的卷。

### Manual Mode

适合希望自行管理 VeraCrypt 加密卷的用户。

1. 在 VeraCrypt 中手动挂载加密容器。
2. 打开 Mypassword.。
3. 选择加密卷中的密码库目录。
4. 使用密码库。
5. 点击 `Lock` 退出程序。
6. 在 VeraCrypt 中自行卸载加密卷。

Manual 模式下，Mypassword. 不会卸载由用户自行挂载的卷。

更多操作说明请参阅 [中文用户手册](USER_GUIDE.zh-CN.md)。

## Data Format / 数据格式

Mypassword. 使用 Markdown 文件保存记录，每条记录对应一个独立的 `.md` 文件。

典型目录结构：

```text
P:\Passwords\
├── accounts\
│   └── example.md
├── digital-assets\
├── Attachments\
├── Exports\
├── .Trash\
└── layout.json
```

上述路径和盘符均为示例。

记录使用 YAML Frontmatter 保存结构化信息，Markdown 正文保存备注及附件引用。

示例：

```markdown
---
schema_version: 1
id: example-record-001
title: Example
category: accounts
updated: "2026-01-01"
fields:
  - id: field-001
    key: username
    label: 用户名
    value: user@example.com
    secret: false
  - id: field-002
    key: password
    label: 密码
    value: ""
    secret: true
---

## Notes

Example record.
```

字段数量及顺序不固定，支持自定义 key、名称、内容及敏感属性。

每条记录的 ID 应保持唯一且稳定。

卡片排列顺序单独保存在 `layout.json` 中，不会因排序而改写记录正文。

附件可以独立保存在加密卷内部。目前程序仅显示附件引用，不直接打开或修改附件。

这种数据格式使用户可以在不依赖 Mypassword. 的情况下访问、整理及迁移自己的记录。

## Security Model / 安全模型

Mypassword. 本身不重新实现密码学算法，而是依赖 VeraCrypt 提供加密容器保护。

程序不会保存 VeraCrypt 主密码。

桌面版通过 Rust 后端执行受限文件访问，主要安全措施包括：

- 每次打开密码库时建立新的目录访问授权。
- 验证 VeraCrypt 挂载设备及容器身份。
- 使用密码库根目录标识辅助核验目录身份。
- 防止旧会话接管重新挂载的卷。
- 限制文件操作范围，防止路径越界。
- 拒绝不符合安全要求的符号链接、Junction 和硬链接。
- 写入时使用同目录临时文件、原子替换及重读验证。
- 检测文件在编辑期间是否被外部程序修改。
- 删除记录前进行卷内备份。
- Managed 模式仅卸载符合本次会话归属条件的卷。
- 异常退出后不恢复旧会话授权。

密码库根目录的内部标识仅用于辅助目录身份验证，不包含密码或记录正文，也不单独构成加密证明。

CSV 导出文件可能包含明文敏感信息，应妥善保管。

敏感字段的隐藏显示功能用于降低屏幕信息暴露风险，并不提供独立的字段级加密。

### Security Limitations

- 加密卷处于挂载状态时，具有相应权限的其他程序仍可能访问其中的数据。
- Mypassword. 无法保护数据免受已控制操作系统的恶意软件读取。
- 剪贴板、操作系统和运行时组件可能保留使用痕迹。
- 程序退出不一定意味着 VeraCrypt 加密卷已经成功卸载。
- Portable 不等于完全无痕运行。
- 本项目尚未接受独立的专业安全审计。

请始终保留独立备份，并在使用结束后确认加密卷已经卸载。

## Architecture / 技术架构

Mypassword. 以 Tauri 桌面版作为正式使用版本，同时保留轻量、离线、无安装的 HTML 备用版；两者共用前端界面、数据模型和图标资源。

```text
Mypassword.
    │
    ├── HTML / CSS / JavaScript
    │       └── Shared data model
    │
    └── Storage Adapter
            ├── Web
            │    └── File System Access API
            │
            └── Tauri
                 └── Rust backend
                      ├── Native file operations
                      ├── Vault authorization
                      └── VeraCrypt lifecycle
```

主要技术：

- Tauri 2
- Rust
- Vanilla JavaScript
- HTML / CSS
- Markdown / YAML
- VeraCrypt
- Simple Icons
- Microsoft Edge WebView2

桌面版不需要单独启动本地 Web 服务即可运行正式发行构建。

Web 备用版通过浏览器 File System Access API 访问用户手动授权的目录，其权限模型与桌面版不同。

## Web 备用版 / Offline HTML

Web 版仅作为轻量备用入口。先由用户自行使用 VeraCrypt 挂载加密卷，再在支持 File System Access API 的浏览器中通过 `file://` 直接打开 `web/index.html`。点击打开密码库按钮，手动选择并授权卷内的密码库目录。页面与桌面版共用前端源码、Markdown 数据模型及本地图标；HTML 页面本身无需安装、联网、本地服务器或单独构建。

Web 版不启动、管理或卸载 VeraCrypt，也不创建独立 Chrome 用户数据目录。关闭网页或使用页面 Lock 后，用户仍须自行确认文件写入完成、关闭占用该卷的文件，并在 VeraCrypt 中卸载加密卷。浏览器的目录授权与桌面版的 Rust 会话授权不同；卷处于挂载状态时，其他有权限的程序仍可能访问其中的数据。

## Development / 开发与构建

### 开发环境

- Rust stable
- Windows MSVC x64 工具链
- Tauri CLI 2
- Microsoft Edge WebView2 Runtime
- Node.js（用于 JavaScript 测试）

### 前端构建

在项目根目录运行：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-frontend.ps1
```

前端唯一源码位于 `web/`，公共图标资源位于 `assets/`。前端资源通过白名单构建进入 `dist/`，再由 Tauri 纳入桌面程序。Web 备用版可直接打开 `web/index.html`，无需额外构建或本地服务器。

### 开发模式

```powershell
cargo tauri dev --target x86_64-pc-windows-msvc --no-watch
```

Tauri Dev 运行环境与独立发行 EXE 存在差异。

涉及 VeraCrypt 生命周期、连续启动和退出的正式验收，应使用独立构建的 EXE，而不是仅依赖 Dev 模式。

### Release 构建

```powershell
cargo tauri build --no-bundle --target x86_64-pc-windows-msvc
```

项目提供白名单式 Portable 打包脚本：

```text
scripts/package-portable.ps1
```

发行包不应包含个人配置、真实加密容器、密码记录、测试密码或诊断日志。打包脚本默认输出到项目内的 `releases/v<版本号>/`；验证构建时可指定独立的 `-OutputRoot`。

### 测试

Rust 测试：

```powershell
cd src-tauri
cargo test --target x86_64-pc-windows-msvc
```

前端数据模型测试：

```powershell
node tests/storage-model.test.js
```

其他专项测试位于 `tests/` 目录。

测试应使用完全虚构的数据及独立测试容器，不应直接操作真实密码库。

## Roadmap / 开发计划

### v0.1.0

- [x] 本地 Markdown 密码档案管理。
- [x] Tauri Windows 桌面版。
- [x] Manual / Managed 模式。
- [x] VeraCrypt 挂载生命周期管理。
- [x] Portable 配置及相对路径支持。
- [x] 文件操作与主要安全边界测试。
- [x] Windows x64 Portable 发行构建。
- [x] 中文用户操作手册。
- [ ] 扩大跨电脑兼容性测试。

### v0.2.0（Planned）

- [ ] 首次创建密码库向导。
- [ ] 自动选择空闲挂载盘符。
- [ ] 简化首次配置流程。
- [ ] 研究更完整的便携发行方案。

开发计划可能根据实际测试结果和用户反馈进行调整。

## Feedback / 问题反馈

欢迎通过 GitHub Issues 提交问题和建议。

报告问题时，建议提供：

- Mypassword. 版本。
- Windows 系统版本。
- Manual 或 Managed 模式。
- VeraCrypt 版本。
- 错误信息及复现步骤。

请勿在公开 Issue 中上传真实密码、主密码、加密容器、个人配置或包含敏感信息的截图。

涉及安全漏洞时，请优先考虑非公开报告方式，避免在漏洞处理前公开可被利用的细节。

## License / 许可证

Copyright (c) 2026 oberserverzero-Jessee

本项目所有者有权授权的原创部分采用 [MIT License](LICENSE)。

第三方组件及素材继续适用其各自的许可证、版权声明及其他适用的权利限制。

详见：

- [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)
- [licenses/](licenses/)

Simple Icons 图标来自 [Simple Icons](https://github.com/simple-icons/simple-icons)。上游项目的 CC0 声明不代表每个品牌图标均采用 CC0；原始许可证、完整免责声明、图标元数据及逐图标许可清单随发行包保留。品牌图标仅用于识别用户记录对应的网站、应用程序和服务，不代表任何官方关联、认可或背书。Mypassword. 的 MIT License 不覆盖或替代第三方素材的适用许可。

如相关权利人希望补充署名、修正声明或移除素材，请通过本仓库的 [GitHub Issues](../../issues) 提出，说明涉及的图标及请求。

VeraCrypt 和 Microsoft Edge WebView2 为独立的外部组件，不适用本项目的 MIT 许可证。

## Disclaimer / 免责声明

Mypassword. 是一个处于早期开发阶段的个人开源项目。

软件按现状提供，不提供任何形式的安全性、可靠性或适用性保证。

用户应自行管理加密容器、主密码及数据备份。

在确认软件符合自身使用需求之前，请勿将唯一一份重要数据迁入密码库。

---

**Mypassword.**

Your passwords. Your archives. Yours alone.

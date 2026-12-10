# Mypassword

Windows x64 Portable 用户请先阅读 [中文用户手册](USER_GUIDE.zh-CN.md)。发行 ZIP 仅包含 Mypassword. 程序和文档；VeraCrypt Portable 需从[官方网站](https://veracrypt.io/en/Downloads.html)自行下载，WebView2 Runtime 由 Windows 提供或另行安装。VeraCrypt 便携模式可能需要管理员权限。

项目所有者有权授权的原创部分采用 [MIT License](LICENSE)，版权持有人为 oberserverzero-Jessee。Rust 依赖、Simple Icons 和其他第三方素材各自适用原许可证及声明，详见 [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)；MIT 不覆盖 VeraCrypt 或第三方组件。

本仓库同时保留桌面版和早期 Web 版。Portable 发行版运行 `mypassword.exe`，使用方式见中文用户手册。源代码目录中的 Web 版可双击 `launch.cmd` 挂载 VeraCrypt 并打开 Chrome；双击 `lock.cmd` 关闭专用浏览器并卸载卷。网页打开后，手动选择挂载卷中的**密码库根目录**。Chrome 的目录权限需要用户点击授权，页面无法根据 `V:\...` 路径自行取得权限。

## Tauri 桌面版存储

桌面版与 Web 版共用卡片界面和 `data.js` 数据格式，通过不同 Storage Adapter 访问文件。Manual 模式由用户自行挂载、选择卷内密码库目录，Lock 不卸载用户的卷；Managed 模式由应用请求 VeraCrypt 挂载并在核验身份后授权访问，Lock 仅卸载本次应用负责挂载的卷。保存的配置路径本身不构成文件访问授权。

桌面版配置固定在实际运行的 `mypassword.exe` 所在目录下的 `config/config.json`。首次运行自动创建未配置状态并要求选择 Manual 或 Managed；发现旧 AppData 配置时先询问是否复制，拒绝则创建全新配置，旧文件始终保留。移动或复制整个程序文件夹后，两份程序各用自己的配置；Managed 的 VeraCrypt 程序和容器若位于 EXE 所在文件夹内，会自动保存相对路径并随文件夹移动；外部文件保留绝对路径，换电脑后可能需重新选择。配置目录不可写时会报错，不回退 AppData。开发版也使用其自身 EXE 旁的配置。

桌面版检查所选盘符是否指向 VeraCrypt 设备、目录是否仍存在，以及根目录中的 `.mypassword-root.json` 标识。旧密码库首次选择时会询问是否在该加密目录中创建标识；取消则不授权也不写入。标识只含格式版本和随机 ID，不含密码、记录正文或容器路径。每次文件操作前都会重新核对挂载设备和标识，若卷卸载或目录被替换则停止操作。

桌面版文件读写仅限所选根目录内的 Markdown、`layout.json`、`.Trash` 与 `Exports`。写入先落到同目录临时文件，再替换或创建目标，随后重读验证。CSV 导入例外地允许从任意位置选择**一个** CSV：Rust 原生文件对话框一次性读取其内容，不向网页暴露任意路径读取接口；导入生成的 Markdown 仍只能写入已授权根目录。CSV 解析继续使用 `data.js`。

纯 Web 版继续使用 Chrome 的目录和 CSV 文件选择器。桌面版首次构建可在项目根目录运行 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-frontend.ps1`，再运行 `cargo tauri dev --target x86_64-pc-windows-msvc --no-watch`。隔离测试使用 `node tests/storage-model.test.js` 和在 `src-tauri` 下运行 `cargo test --target x86_64-pc-windows-msvc`；测试仅创建临时虚构记录。

## 目录与记录

```text
V:\mypasswod\
  digital-assets\
    steam.md
  Attachments\
    Steam\
      recovery.txt
  Exports\
```

每条记录一个 `.md`，分类取自所在目录。`id` 应全库唯一且稳定，建议文件名为 `<id>.md`。附件单独存储，正文中保留相对路径；当前界面显示引用路径，不打开或修改附件。

文件使用 `schema_version: 1` 的 YAML Frontmatter：`id`、`title`、`category`、`updated` 和 `fields`。每个字段包含独立 `id`、可重复或留空的 `key`、`label`、`value`、布尔型 `secret`。旧文件没有字段 ID 时会先以位置生成临时稳定 ID，下一次保存写入 MD。字段数量与顺序不固定；保存时保留未知的顶层元数据和字段附加行。正文 Markdown 保留备注与附件列表。程序支持普通标量、单引号和 JSON 风格双引号；已知字段的 `|` 多行标量暂不支持，遇到不支持的文件会跳过，避免误写。

双击字段左侧名称或右侧内容可单独编辑；键盘聚焦后按 F2（普通内容也可按 Enter）可编辑。左侧窄握柄可拖动字段排序。字段编辑支持 url、username、password、email、phone、recovery_code 预设，也可输入自定义 key；预设会填入默认名称，新建 password/recovery_code 默认隐藏。双击卡片标题可编辑名称、分类目录、图标和备注正文；分类下拉列出已有目录，也可新建。分类修改会在新目录写入并验证 MD 后移除原文件。保存前会检查磁盘文件是否仍与加载时相同，写入流关闭后还会重新读取验证；失败时编辑窗口保持打开并显示错误。

搜索实时过滤标题、分类、备注、字段 key/名称及非敏感字段值，默认不搜索 `secret: true` 的值。清空搜索恢复原有排序与展开状态。

卡片默认显示前三个字段；居中的箭头标出隐藏字段数，点击后展开全部字段并让卡片随内容增长，再次点击收起。密码字段在展开后仍保持遮罩。`url` 字段中的有效 `http/https` 地址悬停时显示蓝色下划线，单击会在同一独立 Chrome 隐身实例的新标签页打开。

每个字段旁保留复制及敏感字段显示/隐藏图标。复制会将该字段的原始值放入系统剪贴板，包括敏感字段；用完请注意清理剪贴板。

卡片左上角的 44px 图标从本地 `assets/simple-icons/icons/` 与本地生成的 `brand-data.js` 读取。依次匹配手动指定、网址域名、Android 包名、标题；匹配后用品牌 hex 色值生成低饱和背景，并以白色显示原始 SVG 图形。只有无法匹配时才显示标题首字母，底色由记录 ID 确定。可在详情编辑中的“本地图标”填写 `steam` 这样的 Simple Icons slug，或填写 `custom/foo.svg` 并把 `foo.svg` 放在项目的 `assets/custom-icons/`。自定义图标文件不应含凭据。

卡片右上角的浅色三角是排序手柄。清除搜索和分类筛选后，按住约 0.18 秒拖动，再松手保存顺序。顺序只写入所选加密密码库根目录的 `layout.json`，格式为 `{"schema_version":1,"order":["记录ID",...]}`；不会为卡片排序改写记录 MD，也不会写入 LocalStorage。若 `layout.json` 无效或在本次操作期间被外部改动，排序写入会停止。

字段编辑弹窗可删除字段；双击标题打开的卡片编辑弹窗可删除整张卡片。删除前会把原 MD 备份到所选加密根目录的 `.Trash`。删除卡片不会删除附件。`.Trash` 不参与记录扫描；需要恢复时可手动取回其中的 MD。

卡片区最下方的 `＋` 会创建一条“新记录”，包含值为空的 url、username、password 三个可编辑字段；password 默认隐藏。若选中了分类筛选器，新记录放入该分类；否则放入 `uncategorized`。创建后打开卡片编辑框。

## CSV

CSV 每个字段占一行，同一记录的元数据重复。列为：`id,title,category,updated,field_key,field_label,field_value,field_secret,field_order,body,field_id`；导入旧 CSV 时 `field_id` 可省略。`body` 是完整的 Markdown 正文。导入时已有记录 ID 或同名文件会跳过，不会覆盖。导出文件写入所选密码库根目录的 `Exports`，其中的敏感字段是明文，仅因卷已挂载而受 VeraCrypt 保护。

导入按钮也识别 Google 密码管理器导出的 `name,url,username,password,note` CSV（其中 `url,username,password` 必需）。每行生成 `imported-google/<id>.md`：网址和用户名为普通字段，密码为敏感字段，`note` 放入正文备注。重复的相同网址、用户名及密码组合会跳过。Google 导出的源 CSV 通常在未加密目录，导入后请自行安全删除。

导出对可能被电子表格当成公式的单元格添加前导制表符；本应用重新导入时会还原。若用 Excel 等程序编辑再保存，公式防护和往返还原未必保持可靠。

**只选择加密卷中的密码库根目录。**浏览器目录选择器不会向页面暴露真实绝对路径，程序无法自行证明所选目录属于 `V:`。真实凭据不得放在项目源码、未加密的 CSV 或构建产物中。旧的 `test.md` 示例格式不会自动迁移。
